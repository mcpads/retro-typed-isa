//! Induction for a nonempty consecutive prefix and its padding.

use super::{GuardError, Proof, guard::target};
use crate::ByteSpan;
use ::sm83::{
    AluOperation::{Add, Cp, Or},
    ByteOperand::{A, B, C, IndirectHl},
    Condition::{self, Nz, Z},
    IndirectAddress, Instruction as I,
    Register16::Hl,
};
use std::ops::Range;

use GuardError::Invalid;

impl Proof {
    /// Check a read-only scan with HL as cursor, B as remaining count,
    /// and C as prefix length. The valid bytes are a nonempty prefix of
    /// `first, first + 1, ...` followed only by `padding`. The values must
    /// fit in one byte and the padding cannot also be a prefix value.
    ///
    /// Check the setup, an indexed comparison against (HL), a padding loop
    /// starting at the first mismatch, and the final nonempty test.
    /// Conditional and unconditional edges may use JR or JP. Success falls
    /// through to the exclusive end with the length in C. All other inputs
    /// branch to `reject`. The caller provides a stable readable source,
    /// including two reads at the first mismatch, and checks both exits.
    pub fn verify_padded_prefix(
        &self,
        interval: Range<u16>,
        source: ByteSpan,
        first: u8,
        padding: u8,
        reject: u16,
    ) -> Result<(), GuardError> {
        self.verify_single_entry(interval.clone())?;
        let start = interval.start;
        if source.last() >= u32::from(u16::MAX) {
            return Err(Invalid(start, "wrapping prefix cursor"));
        }
        let count = u8::try_from(source.last() - source.first() + 1)
            .map_err(|_| Invalid(start, "prefix count does not fit B"))?;
        if first
            .checked_add(count - 1)
            .is_none_or(|last| (first..=last).contains(&padding))
            || (start..=interval.end).contains(&reject)
        {
            return Err(Invalid(start, "invalid prefix range, padding or reject PC"));
        }
        let mut code = Scan {
            proof: self,
            pc: start,
            end: interval.end,
        };
        code.expect(I::Load16Immediate(Hl, source.first() as u16))?;
        code.expect(I::Load8Immediate(B, count))?;
        code.expect(I::Load8Immediate(C, 0))?;

        // At position k < count, C = k, B = count - k, HL = base + k.
        // The mismatch edge must not consume the nonmatching byte.
        let prefix = code.pc;
        code.expect(I::Load8(A, C))?;
        code.expect(I::AluImmediate(Add, first))?;
        code.expect(I::Alu8(Cp, IndirectHl))?;
        let mismatch = code.branch(Some(Nz))?;
        code.expect(I::Increment8(C))?;
        code.expect(I::Increment16(Hl))?;
        code.expect(I::Decrement8(B))?;
        code.edge(Some(Nz), prefix)?;
        let full = code.branch(None)?;

        // The second loop preserves C while consuming exactly B more
        // bytes, rejecting even a valid prefix byte after a gap.
        code.join(mismatch)?;
        code.expect(I::LoadAFromIndirect(IndirectAddress::HlIncrement))?;
        code.expect(I::AluImmediate(Cp, padding))?;
        code.edge(Some(Nz), reject)?;
        code.expect(I::Decrement8(B))?;
        code.edge(Some(Nz), mismatch)?;
        code.join(full)?;
        code.expect(I::Load8(A, C))?;
        code.expect(I::Alu8(Or, A))?;
        code.edge(Some(Z), reject)?;
        code.join(interval.end)
    }
}

struct Scan<'a> {
    proof: &'a Proof,
    pc: u16,
    end: u16,
}

impl Scan<'_> {
    fn next(&mut self) -> Result<I, GuardError> {
        let pc = self.pc;
        if pc >= self.end {
            return Err(Invalid(pc, "incomplete prefix scan"));
        }
        // verify_single_entry established contiguous nonwrapping instructions.
        let op = self
            .proof
            .before
            .get(&pc)
            .and_then(|(_, op)| *op)
            .ok_or(Invalid(pc, "missing prefix step"))?;
        self.pc += op.encoded_len() as u16;
        Ok(op)
    }

    fn expect(&mut self, expected: I) -> Result<(), GuardError> {
        let at = self.pc;
        if self.next()? != expected {
            return Err(Invalid(at, "unexpected prefix scan instruction"));
        }
        Ok(())
    }

    fn branch(&mut self, expected: Option<Condition>) -> Result<u16, GuardError> {
        let at = self.pc;
        let op = self.next()?;
        let cc = match op {
            I::Jump(_) | I::JumpRelative(_) => None,
            I::JumpIf(cc, _) | I::JumpRelativeIf(cc, _) => Some(cc),
            _ => return Err(Invalid(at, "missing prefix branch")),
        };
        if cc != expected {
            return Err(Invalid(at, "wrong prefix branch condition"));
        }
        target(at, &op).ok_or(Invalid(at, "missing prefix branch target"))
    }

    fn edge(&mut self, cc: Option<Condition>, dest: u16) -> Result<(), GuardError> {
        let at = self.pc;
        if self.branch(cc)? != dest {
            return Err(Invalid(at, "wrong prefix branch target"));
        }
        Ok(())
    }

    fn join(&self, expected: u16) -> Result<(), GuardError> {
        if self.pc != expected {
            return Err(Invalid(self.pc, "unexpected prefix scan boundary"));
        }
        Ok(())
    }
}
