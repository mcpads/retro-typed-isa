//! Sample the target at the owner, then discharge the interface at the slot.
use super::{
    Call, Contract, Function, Local, Output, Violation,
    architecture::{CopyMode, Machine, Op, Register},
    stack::Stack,
    values::{Registers, Value},
};
use std::collections::BTreeMap;
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, LocatedPoint, PathAction, PathStep,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending<A> {
    Call { site: A, target: A, resume: A },
    Return,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Frame<A, R> {
    pub depth: u32,
    regs: Registers<R>,
    stack: Stack<R>,
    pending: Option<Pending<A>>,
}

pub(super) fn address(value: u64, ee: bool) -> u64 {
    if ee { value & 0xffff_ffff } else { value }
}

pub(super) fn adjust(depth: u32, n: i16, arguments: u32) -> Option<u32> {
    let after = depth.checked_add_signed(-i32::from(n))?;
    after.checked_add(arguments)?;
    Some(after)
}

impl<A: Copy + Ord + Into<u64>, R: Register> Frame<A, R> {
    pub(super) fn new() -> Self {
        Self {
            depth: 0,
            regs: Registers::entry(),
            stack: Stack::new(),
            pending: None,
        }
    }

    pub(super) fn join(&self, other: &Self, contract: &Contract<'_, R>) -> Option<Self> {
        if self.depth != other.depth || self.pending != other.pending {
            return None;
        }
        let mut result = self.clone();
        result.regs.join(&other.regs, contract);
        result.stack.join(&other.stack, contract);
        Some(result)
    }

    fn check_exit(&self, contract: &Contract<'_, R>) -> Result<(), Violation<A, R>> {
        if self.depth != 0 {
            return Err(Violation::Stack);
        }
        for &r in contract.preserves {
            if !self.regs.get(r).matches_entry(r, contract) {
                return Err(Violation::Register(r));
            }
        }
        for &r in contract.preserves_upper {
            if self.regs.high[r.number()] != Value::Upper(r) {
                return Err(Violation::Upper(r));
            }
        }
        for (r, output) in contract.returns {
            let value = self.regs.get(*r);
            let ok = match output {
                Output::Entry(source) => value.matches_entry(*source, contract),
                Output::Range(range) => value.within(contract, range),
            };
            if !ok {
                return Err(Violation::Register(*r));
            }
        }
        Ok(())
    }

    fn resume(
        &mut self,
        caller: &Contract<'_, R>,
        callee: &Contract<'_, R>,
        alignment: u32,
    ) -> Result<(), Violation<A, R>> {
        if !self.depth.is_multiple_of(alignment)
            || u64::from(callee.stack_arguments)
                > u64::from(self.depth) + u64::from(caller.stack_arguments)
        {
            return Err(Violation::Stack);
        }
        for (r, b) in callee.requires {
            if !self.regs.get(*r).within(caller, b) {
                return Err(Violation::Register(*r));
            }
        }
        for &r in callee.word_inputs {
            if !self.regs.get(r).word(caller) {
                return Err(Violation::Register(r));
            }
        }
        let sp = -i64::from(self.depth);
        self.stack
            .forget(sp, sp + i64::from(callee.stack_arguments));
        self.regs = self.regs.after_call(callee);
        Ok(())
    }

    fn plain<S: Machine<CodeLocation = A, Reg = R>>(
        &mut self,
        step: &PathStep<'_, S>,
        contract: &Contract<'_, R>,
    ) -> Result<(), Violation<A, R>> {
        let before = &self.regs;
        let mut next = before.clone();
        for access in &step.semantics.location_accesses {
            if access.kind != AccessKind::Write {
                continue;
            }
            let Some((r, start, len)) = S::gpr(&access.location) else {
                continue;
            };
            if r == R::ZERO {
                continue;
            }
            if start < 8 {
                if r == R::SP {
                    return Err(Violation::Stack);
                }
                let known =
                    if start == 0 && len == 8 && access.occurrence == AccessOccurrence::Always {
                        S::fold(step, r, |source| before.get(source).exact(contract))
                    } else {
                        None
                    };
                next.assign(r, known.map_or(Value::Unknown, Value::constant));
            }
            if start + len > 8 {
                next.high[r.number()] = Value::Unknown;
            }
        }
        self.regs = next;
        Ok(())
    }

    pub(super) fn step<S: Machine<CodeLocation = A, Reg = R>>(
        &mut self,
        step: &PathStep<'_, S>,
        function: &Function<'_, A, S::Instruction, R>,
        alignment: u32,
        entries: &BTreeMap<A, Contract<'_, R>>,
        usage: &mut Local<A>,
    ) -> Result<PathAction, Violation<A, R>> {
        let contract = &function.contract;
        let site = step.point.code_location();
        let pending = self.pending.take();
        let op = S::operation(step.instruction).ok_or(Violation::Unsupported)?;
        match op {
            Op::Plain => self.plain::<S>(step, contract)?,
            Op::Adjust(n) => {
                let after =
                    adjust(self.depth, n, contract.stack_arguments).ok_or(Violation::Stack)?;
                if after < self.depth {
                    self.stack.forget(-i64::from(self.depth), -i64::from(after));
                }
                self.depth = after;
                self.regs.assign(
                    R::SP,
                    if after == 0 {
                        Value::Entry(R::SP)
                    } else {
                        Value::Unknown
                    },
                );
            }
            Op::Copy(dest, src, _) | Op::Add(dest, src, _) | Op::Or(dest, src, _) => {
                if dest == R::SP {
                    return Err(Violation::Stack);
                }
                let input = self.regs.get(src);
                let result = match op {
                    Op::Copy(_, _, CopyMode::Word) if !input.word(contract) => Value::Unknown,
                    Op::Copy(_, _, CopyMode::SignExtend) => input.load(4, true, contract),
                    #[cfg(feature = "r5900")]
                    Op::Copy(_, _, CopyMode::Packed) if dest != R::ZERO => {
                        self.regs.high[dest.number()] = self.regs.high[src.number()];
                        input
                    }
                    Op::Add(_, _, n) if n != 0 => input
                        .exact(contract)
                        .map(|v| Value::constant(v.wrapping_add_signed(n.into())))
                        .unwrap_or(Value::Unknown),
                    Op::Or(_, _, n) if n != 0 => input
                        .exact(contract)
                        .map(|v| Value::constant(v | u64::from(n)))
                        .unwrap_or(Value::Unknown),
                    _ => input,
                };
                self.regs.assign(dest, result);
            }
            Op::Memory(data, r, disp) => self
                .stack
                .access(
                    &mut self.regs,
                    contract,
                    self.depth,
                    alignment,
                    (data, r, disp),
                )
                .ok_or(Violation::Stack)?,
            Op::Call(source) => {
                let ControlAction::LinkedTransfer {
                    target,
                    return_site,
                } = &step.semantics.control_flow.action
                else {
                    return Err(Violation::Unsupported);
                };
                let target = match (source, target) {
                    (None, ControlTarget::Direct(point)) => point.code_location(),
                    (Some(r), ControlTarget::Indirect(_)) => {
                        let sampled = self
                            .regs
                            .get(r)
                            .exact(contract)
                            .ok_or(Violation::Indirect(site))?;
                        function
                            .indirect
                            .iter()
                            .find(|&&(owner, target)| {
                                owner == site && target.into() == address(sampled, R::EE)
                            })
                            .ok_or(Violation::Indirect(site))?
                            .1
                    }
                    _ => return Err(Violation::Unsupported),
                };
                let resume = return_site.code_location();
                self.regs.assign(R::RA, Value::constant(resume.into()));
                self.pending = Some(Pending::Call {
                    site,
                    target,
                    resume,
                });
            }
            Op::Return => {
                if !self.regs.get(R::RA).returns_to_caller() {
                    return Err(Violation::Link);
                }
                self.pending = Some(Pending::Return);
            }
        }
        let Some(action) = pending else {
            return Ok(PathAction::Continue);
        };
        if step.slot_owner.is_none() || self.pending.is_some() {
            return Err(Violation::Unsupported);
        }
        match action {
            Pending::Call {
                site,
                target,
                resume,
            } => {
                if self.regs.get(R::RA).exact(contract) != Some(resume.into()) {
                    return Err(Violation::Link);
                }
                let callee = entries.get(&target).ok_or(Violation::Target(target))?;
                self.resume(contract, callee, alignment)?;
                usage.call(Call {
                    site,
                    target,
                    depth: self.depth,
                });
                Ok(PathAction::ResumeCall)
            }
            Pending::Return => {
                self.check_exit(contract)?;
                Ok(PathAction::Exit)
            }
        }
    }
}
