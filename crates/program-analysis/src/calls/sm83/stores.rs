//! Induction over counted stores with one output cursor across loops.

use super::{Frame, GuardError, Proof, guard::target};
use crate::ByteSpan;
use ::sm83::{
    ByteOperand::B, ByteRegister as R, Condition::Nz, IndirectAddress, Instruction as I,
    InstructionSemantics, Location, Register16, Sm83, StackRegister,
};
use std::ops::Range;
use typed_isa_core::{AccessKind, FlowGraph, PathAction, PathError};

use GuardError::Invalid;

/// One B-controlled loop in a sequence sharing a forward DE cursor.
#[derive(Clone, Copy, Debug)]
pub struct StoreLoop<'a> {
    /// First instruction of each iteration, after its setup.
    pub head: u16,
    /// Instruction addresses of the stores through DE, in order in one pass.
    pub stores: &'a [u16],
    /// Exact nonempty destination of all iterations of this loop.
    pub destination: ByteSpan,
}

impl Proof {
    /// Verify the stores of a single-entry interval, from the first setup
    /// through the final NZ back edge. The exclusive end immediately follows
    /// that branch. Load DE once, and B from a nonzero immediate per loop.
    /// INC DE between loops can skip bytes that must remain untouched.
    ///
    /// Each pass must reach its back edge with B decremented, Z still from
    /// that decrement and DE advanced by the number of stores. Both sides
    /// of internal branches are checked. Only local pushes, calls and the
    /// declared byte stores may write memory. The caller establishes ordinary
    /// memory behavior, mapping, stack separation and that callees leave the
    /// output alone. Full coverage is conditional on normal fallthrough.
    /// Use [Self::verify_word_packing] to also check the stored bits.
    ///
    /// # Example
    ///
    /// Share DE across two loops, skip a reserved byte and reject an
    /// allocation that is one byte too short for the second loop.
    ///
    #[doc = concat!("```rust\n", include_str!("../../../examples/checked_sm83_stores.rs"), "\n```")]
    pub fn verify_counted_stores(
        &self,
        interval: Range<u16>,
        loops: &[StoreLoop<'_>],
    ) -> Result<(), GuardError> {
        self.verify_single_entry(interval.clone())?;
        let mut next = interval.start;
        let mut cursor = None;
        for &StoreLoop {
            head,
            stores,
            destination,
        } in loops
        {
            self.check_loop(&(next..interval.end), head, destination)?;
            let mut count = None;
            for (&pc, (_, op)) in self.before.range(next..head) {
                match *op {
                    Some(I::Load16Immediate(Register16::De, base)) if cursor.is_none() => {
                        cursor = Some(u32::from(base));
                    }
                    Some(I::Increment16(Register16::De)) => {
                        let base = cursor.ok_or(Invalid(pc, "missing store cursor"))?;
                        cursor = Some(base + 1);
                    }
                    Some(I::Load8Immediate(B, n)) if count.is_none() && n != 0 => {
                        count = Some((pc, n));
                    }
                    Some(I::Load16Immediate(Register16::Hl, _) | I::Nop) => {}
                    _ => return Err(Invalid(pc, "invalid counted store setup")),
                }
            }
            let (site, n) = count.ok_or(Invalid(next, "missing store count"))?;
            if cursor != Some(destination.first()) {
                return Err(Invalid(next, "unexpected store destination"));
            }
            if stores.len().checked_mul(usize::from(n))
                != Some((destination.last() - destination.first() + 1) as usize)
            {
                return Err(Invalid(site, "unexpected counted store length"));
            }
            next = self.store_pass(head..interval.end, stores)?;
            cursor = Some(destination.last() + 1);
        }
        if next != interval.end {
            return Err(Invalid(next, "incomplete counted store interval"));
        }
        Ok(())
    }

    fn store_pass(&self, range: Range<u16>, stores: &[u16]) -> Result<u16, GuardError> {
        let mut code = Vec::new();
        let head = range.start;
        for (&pc, (_, op)) in self.before.range(range) {
            let op = op.ok_or(Invalid(pc, "missing store loop instruction"))?;
            if target(pc, &op) != Some(head) {
                code.push((pc, op));
                continue;
            }
            if !matches!(op, I::JumpIf(Nz, _) | I::JumpRelativeIf(Nz, _)) {
                return Err(Invalid(pc, "expected NZ store loop back edge"));
            }
            // Cut just this edge. The terminal marker has no frame effect.
            // No path may bypass the test, including a conditional return.
            code.push((pc, I::Return));
            FlowGraph::<Sm83>::verify_paths_with_join(
                &code,
                head,
                |_, _| false,
                Pass::new(),
                Pass::join,
                |step, pass| {
                    let here = *step.point;
                    if here == pc {
                        pass.finish(pc, stores.len())?;
                        return Ok(PathAction::Exit);
                    }
                    let frame = &self.before[&here].0;
                    pass.step(here, *step.instruction, step.semantics, frame, stores)
                },
            )
            .map_err(|e| match e {
                PathError::Rejected(_, error) => error,
                PathError::Conflict(i) => Invalid(code[i].0, "inconsistent store progress"),
                PathError::Outside(i) => Invalid(code[i].0, "exit from store loop body"),
                _ => Invalid(head, "invalid store loop control flow"),
            })?;
            return Ok(pc + op.encoded_len() as u16);
        }
        Err(Invalid(head, "missing store loop back edge"))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Counter {
    Entry,
    Decremented, // B = entry B - 1, and Z describes that result.
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Save {
    Count,
    Cursor(usize),
}

// At the start of pass k, DE = base + k * width and B = count - k.
// Track DE relative to that value. A local save also names the actual
// PUSH so a callee replacing even one byte invalidates the whole word.
#[derive(Clone, PartialEq, Eq)]
struct Pass {
    written: usize,
    de: Option<usize>,
    b: Counter,
    saves: Vec<Option<(u16, Save)>>,
}

impl Pass {
    fn new() -> Self {
        Self {
            written: 0,
            de: Some(0),
            b: Counter::Entry,
            saves: Vec::new(),
        }
    }

    fn join(&self, other: &Self) -> Option<Self> {
        if self.written != other.written || self.saves.len() != other.saves.len() {
            return None;
        }
        let mut common = self.clone();
        if self.de != other.de {
            common.de = None;
        }
        if self.b != other.b {
            common.b = Counter::Unknown;
        }
        for (a, b) in common.saves.iter_mut().zip(&other.saves) {
            if a != b {
                *a = None;
            }
        }
        Some(common)
    }

    fn finish(&self, pc: u16, width: usize) -> Result<(), GuardError> {
        if self.written != width || self.de != Some(width) {
            return Err(Invalid(pc, "incomplete stores or wrong final DE"));
        }
        if self.b != Counter::Decremented || !self.saves.is_empty() {
            return Err(Invalid(pc, "unproved store loop counter or flags"));
        }
        Ok(())
    }

    fn step(
        &mut self,
        pc: u16,
        op: I,
        facts: &InstructionSemantics,
        frame: &Frame,
        stores: &[u16],
    ) -> Result<PathAction, GuardError> {
        let writes = |r| facts.may_write::<Sm83>(&Location::Register(r));
        match op {
            I::Call(_) | I::Restart(_) => {
                self.de = None;
                self.b = Counter::Unknown;
                return Ok(PathAction::ResumeCall);
            }
            I::Push(pair) => {
                let saved = match pair {
                    StackRegister::Bc if self.b == Counter::Entry => Some(Save::Count),
                    StackRegister::De => self.de.map(Save::Cursor),
                    _ => None,
                };
                self.saves.push(saved.map(|s| (pc, s)));
            }
            I::Pop(pair) => {
                let saved = self
                    .saves
                    .pop()
                    .ok_or(Invalid(pc, "POP before loop save"))?;
                let live = saved
                    .filter(|&(push, _)| frame.pushed_word(push, frame.depth() - 2) == Some(0));
                match pair {
                    StackRegister::De => {
                        self.de = match live {
                            Some((_, Save::Cursor(offset))) => Some(offset),
                            _ => None,
                        };
                    }
                    StackRegister::Bc => {
                        self.b = if matches!(live, Some((_, Save::Count))) {
                            Counter::Entry
                        } else {
                            Counter::Unknown
                        };
                    }
                    StackRegister::Af if self.b == Counter::Decremented => {
                        self.b = Counter::Unknown
                    }
                    _ => {}
                }
            }
            I::LoadIndirectFromA(IndirectAddress::De) => {
                if stores.get(self.written) != Some(&pc) || self.de != Some(self.written) {
                    return Err(Invalid(pc, "unexpected store site or DE offset"));
                }
                self.written += 1;
            }
            I::Increment16(Register16::De) => self.de = self.de.map(|n| n + 1),
            I::Decrement8(B) if self.b == Counter::Entry => self.b = Counter::Decremented,
            _ => {
                if writes(R::D) || writes(R::E) {
                    self.de = None;
                }
                if writes(R::B) {
                    self.b = Counter::Unknown;
                }
                for a in &facts.location_accesses {
                    if a.kind == AccessKind::Write {
                        match a.location {
                            Location::Memory(_) => return Err(Invalid(pc, "extra store in loop")),
                            Location::Status(_) if self.b == Counter::Decremented => {
                                self.b = Counter::Unknown;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        Ok(PathAction::Continue)
    }
}
