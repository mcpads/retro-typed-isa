//! Control edges and the two independent groups in a counted scan.

use crate::calls::sm83::{GuardError, Origin, Step};
use GuardError::Invalid;
use sm83::{ByteOperand as B, ByteRegister as R, Condition, Instruction as I, Register16::Hl};

pub(super) fn roles<const N: usize>(pc: u16, registers: [R; N]) -> Result<[B; N], GuardError> {
    let mut operands = [B::A; N];
    for (i, r) in registers.into_iter().enumerate() {
        if registers[..i].contains(&r) {
            return Err(Invalid(pc, "overlapping scan registers"));
        }
        operands[i] = match r {
            R::B => B::B,
            R::C => B::C,
            R::D => B::D,
            R::E => B::E,
            _ => return Err(Invalid(pc, "scan register overlaps A or HL")),
        };
    }
    Ok(operands)
}

pub(super) struct Sequence<T> {
    pub pc: u16,
    steps: T,
}

impl<'a, T: Iterator<Item = Step<'a>>> Sequence<T> {
    pub fn new(steps: T, pc: u16) -> Self {
        Self { steps, pc }
    }

    fn next(&mut self) -> Result<Step<'a>, GuardError> {
        let step = self
            .steps
            .next()
            .ok_or(Invalid(self.pc, "incomplete scan"))?;
        // Proof::instructions checked every boundary and excluded wrapping.
        self.pc += step.instruction.encoded_len() as u16;
        Ok(step)
    }

    pub fn expect(&mut self, expected: I) -> Result<(), GuardError> {
        let step = self.next()?;
        if step.instruction != expected {
            return Err(Invalid(step.pc, "unexpected scan instruction"));
        }
        Ok(())
    }

    pub fn branch(&mut self, expected: Option<Condition>) -> Result<u16, GuardError> {
        let step = self.next()?;
        let cc = match step.instruction {
            I::Jump(_) | I::JumpRelative(_) => None,
            I::JumpIf(cc, _) | I::JumpRelativeIf(cc, _) => Some(cc),
            _ => return Err(Invalid(step.pc, "missing scan branch")),
        };
        if cc != expected {
            return Err(Invalid(step.pc, "wrong scan branch condition"));
        }
        step.branch_target()
            .ok_or(Invalid(step.pc, "missing scan target"))
    }

    pub fn edge(&mut self, cc: Condition, dest: u16) -> Result<(), GuardError> {
        let at = self.pc;
        if self.branch(Some(cc))? != dest {
            return Err(Invalid(at, "wrong scan branch target"));
        }
        Ok(())
    }

    pub fn join(&self, expected: u16) -> Result<(), GuardError> {
        if self.pc != expected {
            return Err(Invalid(self.pc, "unexpected scan boundary"));
        }
        Ok(())
    }

    // The caller has proved the skipped decision with verify_word_routes.
    pub fn skip_to(&mut self, dest: u16) -> Result<(), GuardError> {
        while self.pc < dest {
            self.next()?;
        }
        self.join(dest)
    }

    pub fn setup(
        &mut self,
        base: u16,
        remaining: B,
        count: u8,
        index: B,
    ) -> Result<(), GuardError> {
        self.group([
            I::Load16Immediate(Hl, base),
            I::Load8Immediate(remaining, count),
            I::Load8Immediate(index, 0),
        ])?;
        Ok(())
    }

    pub fn advance(&mut self, index: B, remaining: B, head: u16) -> Result<(), GuardError> {
        let [_, _, decrement] = self.group([
            I::Increment16(Hl),
            I::Increment8(index),
            I::Decrement8(remaining),
        ])?;
        let branch = self.next()?;
        if !matches!(
            branch.instruction,
            I::JumpIf(Condition::Nz, _) | I::JumpRelativeIf(Condition::Nz, _)
        ) || branch.branch_target() != Some(head)
            || branch.frame.flags() != Some(Origin::FlagWrite(decrement))
        {
            return Err(Invalid(
                branch.pc,
                "back edge must test the remaining count",
            ));
        }
        Ok(())
    }

    // Each of the three effects must occur exactly once. Keep the actual
    // producer PC for each role, since only the flag dependency orders them.
    fn group(&mut self, expected: [I; 3]) -> Result<[u16; 3], GuardError> {
        let mut sites = [None; 3];
        for _ in 0..3 {
            let step = self.next()?;
            let Some(i) = expected.iter().position(|op| *op == step.instruction) else {
                return Err(Invalid(step.pc, "unexpected scan update"));
            };
            if sites[i].replace(step.pc).is_some() {
                return Err(Invalid(step.pc, "duplicate scan update"));
            }
        }
        Ok(sites.map(|pc| pc.expect("three distinct scan effects")))
    }
}
