//! Check the target at the owner and the interface at the slot.

use super::{
    Call, CallbackCall, Function, Inputs, Machine, Permit, Policy, RegisterValue, Store, Summary,
    Violation, WordContract, graph, identity, stack::Frame,
};
use std::cell::RefCell;
use typed_isa_core::{ControlAction, ControlTarget, LocatedPoint, PathAction, PathStep};

impl<L: Copy + Eq> Frame<L> {
    pub(super) fn step<S: Machine<Location = L>>(
        &mut self,
        step: &PathStep<'_, S>,
        function: &Function<'_, S::Instruction, L>,
        policy: &Policy<'_, L, impl Fn(Store<'_, L>) -> Permit>,
        usage: &RefCell<graph::Local>,
    ) -> Result<PathAction, Violation<L>> {
        let site = step.point.code_location();
        let flow = &step.semantics.control_flow;
        // The word-stack policy admits one physical bank and profile
        // throughout. A slot must also preserve the selected context.
        if !S::admits(step.instruction, step.point)
            || *step.point != S::point(site)
            || (flow.delay_slot.is_none()
                && flow
                    .fallthrough
                    .is_some_and(|p| p != S::point(p.code_location())))
        {
            return Err(Violation::Transfer);
        }
        // Sample the register before the slot can reuse it. A local jump
        // carries the entire frame to the existing destination node.
        let mut exit = false;
        if let Some(reg) = S::jump_register(step.instruction) {
            let target = self
                .values
                .get(&reg)
                .constant()
                .ok_or(Violation::Jump(site))?;
            exit = function.exit_jumps.contains(&(site, target));
            if !exit && !function.local_jumps.contains(&(site, target)) {
                return Err(Violation::Jump(site));
            }
        }
        // The return target is sampled by the owner, not by its slot.
        if S::is_return(step.instruction) && self.values.get(&S::LINK) != identity(S::LINK) {
            return Err(Violation::Link);
        }
        let indirect =
            S::call_register(step.instruction).map(|reg| (reg, self.values.get(&reg).constant()));
        let guard = self.memory.guard;
        self.apply::<S>(step, function, policy)?;
        if let Some(transfer) = self.transfer.take() {
            if step.slot_owner.is_none() {
                return Err(Violation::Transfer);
            }
            match transfer {
                Transfer::Call {
                    site,
                    target,
                    resume,
                } => {
                    if self.values.get(&S::LINK) != RegisterValue::Constant(resume) {
                        return Err(Violation::Link);
                    }
                    let depth = self.depth();
                    let callee = match target {
                        Some(address) => {
                            if policy.detours.contains(&address) {
                                return Err(Violation::Target(address));
                            }
                            usage.borrow_mut().call(Call {
                                site,
                                target: address,
                                depth,
                            });
                            *policy
                                .entries
                                .get(&address)
                                .ok_or(Violation::Target(address))?
                        }
                        None => {
                            let cb = function
                                .callbacks
                                .iter()
                                .find(|cb| cb.site == site)
                                .ok_or(Violation::Callback(site))?;
                            usage.borrow_mut().callback(CallbackCall {
                                site,
                                word: cb.word,
                                depth,
                            });
                            Summary {
                                contract: cb.contract,
                                words: WordContract {
                                    preserves: cb.preserves,
                                    ..Default::default()
                                },
                            }
                        }
                    };
                    if !depth.is_multiple_of(policy.alignment)
                        || callee.contract.stack_arguments
                            > depth + function.contract.stack_arguments
                    {
                        return Err(Violation::Stack(depth));
                    }
                    if let Some(log) = &policy.observations {
                        // Every revisit receives the join of all earlier inputs.
                        log.borrow_mut().inputs.insert(
                            site,
                            Inputs {
                                values: self.values.clone(),
                                memory: self.memory.clone(),
                            },
                        );
                    }
                    self.resume::<S>(site, target, &callee, function)?;
                    Ok(PathAction::ResumeCall)
                }
                Transfer::Return | Transfer::Exit => {
                    if transfer == Transfer::Exit && self.values.get(&S::LINK) != identity(S::LINK)
                    {
                        return Err(Violation::Link);
                    }
                    self.check_exit(&function.contract)?;
                    self.memory.check_exit(&function.words, &self.values)?;
                    Ok(PathAction::Exit)
                }
            }
        } else {
            match &step.semantics.control_flow.action {
                ControlAction::LinkedTransfer {
                    target,
                    return_site,
                } => {
                    let target = match target {
                        ControlTarget::Direct(p) if S::is_call(step.instruction) => {
                            Some(p.code_location())
                        }
                        ControlTarget::Indirect(_) => {
                            let (reg, exact) = indirect.ok_or(Violation::Indirect(site))?;
                            if let Some(cb) = function.callbacks.iter().find(|cb| cb.site == site) {
                                let invalid = exact.is_some_and(|p| {
                                    p != 0
                                        && (!p.is_multiple_of(S::WIDTH)
                                            || policy.detours.contains(&p)
                                            || policy.literals.contains_key(&(p & !3))
                                            || policy.words.contains(&(p & !3))
                                            || function
                                                .code
                                                .unwrap_or_default()
                                                .iter()
                                                .any(|(pc, _)| *pc == p))
                                });
                                if invalid || !guard.is_some_and(|g| g.proves(reg, cb.word)) {
                                    return Err(Violation::Callback(site));
                                }
                                None
                            } else {
                                Some(
                                    exact
                                        .filter(|&p| function.indirect.contains(&(site, p)))
                                        .ok_or(Violation::Indirect(site))?,
                                )
                            }
                        }
                        _ => return Err(Violation::Transfer),
                    };
                    self.transfer = Some(Transfer::Call {
                        site,
                        target,
                        resume: return_site.code_location(),
                    });
                }
                _ if exit => self.transfer = Some(Transfer::Exit),
                _ if S::is_return(step.instruction) => self.transfer = Some(Transfer::Return),
                _ => {}
            }
            Ok(PathAction::Continue)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Transfer {
    Call {
        site: u32,
        target: Option<u32>,
        resume: u32,
    },
    Return,
    Exit,
}
