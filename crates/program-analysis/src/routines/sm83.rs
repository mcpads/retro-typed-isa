//! Read-only scans over an existing SM83 [Proof].
//!
//! The caller selects the input span, register assignment, failure exit and
//! accepted data. A success exits at the exclusive end of the interval.
//! Establish stable ordinary memory, stack separation and the behavior of
//! both exits separately. The accumulator and the postincrement cursor are
//! A and HL. Each other live role needs its own byte among B, C, D and E.
//!
//! Use [Proof::instructions] for a different instruction family.

#[cfg(kani)]
mod proofs;
mod sequence;

use crate::{
    ByteSpan,
    calls::sm83::{GuardError, Proof},
};
use GuardError::Invalid;
use sequence::{Sequence, roles};
use sm83::{
    AluOperation::{Add, Cp, Or},
    ByteOperand::{A, IndirectHl},
    ByteRegister,
    Condition::{self, Nz, Z},
    IndirectAddress, Instruction as I,
    StackRegister::Af,
};
use std::ops::Range;

/// The buffer, live counters and failure exit for a counted scan.
#[derive(Clone, Copy, Debug)]
pub struct Scan {
    /// Exact extent in bytes, including any unused tail.
    pub source: ByteSpan,
    /// Counts down from the capacity in elements, in 1..=255.
    pub remaining: ByteRegister,
    /// Output of [Self::verify_prefix] or input to [Self::verify_words].
    pub length: ByteRegister,
    /// First instruction reached on any rejection.
    pub reject: u16,
}

/// Additional live roles and common success edge of a word decision.
#[derive(Clone, Copy, Debug)]
pub struct WordStep {
    /// Zero-based slot number.
    pub index: ByteRegister,
    /// Low byte of the word while A holds the high byte.
    pub low: ByteRegister,
    /// First instruction of the common cursor and counter update.
    pub advance: u16,
}

impl Scan {
    /// Require a nonempty run of `first, first + 1, ...` followed only by
    /// `padding`. The two classes must be disjoint and fit in a byte.
    /// Success leaves the run length in [Self::length]. The first mismatch
    /// is read twice. Both loops must test the remaining count with NZ.
    pub fn verify_prefix(
        self,
        proof: &Proof,
        interval: Range<u16>,
        first: u8,
        padding: u8,
    ) -> Result<(), GuardError> {
        let start = interval.start;
        let [remaining, length] = roles(start, [self.remaining, self.length])?;
        let mut code = Sequence::new(proof.instructions(interval.clone())?, start);
        let count = self.capacity(&interval, 1)?;
        if first
            .checked_add(count - 1)
            .is_none_or(|last| (first..=last).contains(&padding))
        {
            return Err(Invalid(start, "invalid prefix range or padding"));
        }
        code.setup(self.source.first() as u16, remaining, count, length)?;

        // After k matches, length = k, remaining = count - k, HL = base + k.
        let prefix = code.pc;
        code.expect(I::Load8(A, length))?;
        code.expect(I::AluImmediate(Add, first))?;
        code.expect(I::Alu8(Cp, IndirectHl))?;
        let mismatch = code.branch(Some(Nz))?;
        code.advance(length, remaining, prefix)?;
        let full = code.branch(None)?;

        // Restart at the first mismatch. The second loop preserves length.
        code.join(mismatch)?;
        code.expect(I::LoadAFromIndirect(IndirectAddress::HlIncrement))?;
        code.expect(I::AluImmediate(Cp, padding))?;
        code.edge(Nz, self.reject)?;
        code.expect(I::Decrement8(remaining))?;
        code.edge(Nz, mismatch)?;
        code.join(full)?;
        code.expect(I::Load8(A, length))?;
        code.expect(I::Alu8(Or, A))?;
        code.edge(Z, self.reject)?;
        code.join(interval.end)
    }

    /// Verify a scan of little-endian words. Establish `length <= capacity`
    /// on entry. At slot k, `used` decides acceptance if k < length and
    /// `unused` decides it otherwise. Both predicates must be stable.
    ///
    /// Each arm restores AF and must route every word to either the same
    /// advance or the rejection exit. See [Proof::verify_word_routes].
    pub fn verify_words(
        self,
        proof: &Proof,
        interval: Range<u16>,
        step: WordStep,
        used: impl Fn(u16) -> bool,
        unused: impl Fn(u16) -> bool,
    ) -> Result<(), GuardError> {
        let start = interval.start;
        let [remaining, length, index, low] =
            roles(start, [self.remaining, self.length, step.index, step.low])?;
        let mut code = Sequence::new(proof.instructions(interval.clone())?, start);
        let capacity = self.capacity(&interval, 2)?;
        code.setup(self.source.first() as u16, remaining, capacity, index)?;

        // At slot k, HL = base + 2*k, index = k, remaining = capacity - k.
        let head = code.pc;
        code.expect(I::LoadAFromIndirect(IndirectAddress::HlIncrement))?;
        code.expect(I::Load8(low, A))?;
        code.expect(I::Load8(A, IndirectHl))?;
        code.expect(I::Push(Af))?;
        code.expect(I::Load8(A, index))?;
        code.expect(I::Alu8(Cp, length))?;
        let below = code.branch(Some(Condition::C))?;
        code.expect(I::Pop(Af))?;
        if !(code.pc < below && below < step.advance && step.advance < interval.end) {
            return Err(Invalid(code.pc, "invalid word scan arms"));
        }
        let exit = |ok| if ok { step.advance } else { self.reject };
        proof.verify_word_routes(code.pc..below, step.low, |w| exit(unused(w)))?;
        code.skip_to(below)?;
        code.expect(I::Pop(Af))?;
        proof.verify_word_routes(code.pc..step.advance, step.low, |w| exit(used(w)))?;
        code.skip_to(step.advance)?;
        code.advance(index, remaining, head)?;
        code.join(interval.end)
    }

    fn capacity(self, interval: &Range<u16>, width: u32) -> Result<u8, GuardError> {
        let start = interval.start;
        if self.source.last() >= u32::from(u16::MAX)
            || (start..=interval.end).contains(&self.reject)
        {
            return Err(Invalid(start, "wrapping scan cursor or invalid reject PC"));
        }
        let bytes = self.source.last() - self.source.first() + 1;
        if !bytes.is_multiple_of(width) || bytes / width > u32::from(u8::MAX) {
            return Err(Invalid(start, "expected 1..=255 complete scan elements"));
        }
        Ok((bytes / width) as u8)
    }
}
