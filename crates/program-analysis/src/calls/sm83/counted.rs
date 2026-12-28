//! Induction over explicitly declared forward byte copies and fills.

#[cfg(kani)]
mod proofs;

use super::{GuardError, Origin, Proof, guard::target};
use crate::ByteSpan;
use ::sm83::{
    AluOperation::{Sub, Xor},
    ByteOperand::{A, B},
    ByteRegister,
    Condition::Nz,
    IndirectAddress, Instruction as I, Register16,
};
use GuardError::Invalid;
use std::ops::Range;

/// One count-controlled copy from a shared source cursor.
#[derive(Clone, Copy, Debug)]
pub struct CopyLoop {
    /// First instruction of each iteration, after the pointer and count setup.
    pub head: u16,
    /// Exact nonempty byte extent written by this loop.
    pub destination: ByteSpan,
}

#[derive(PartialEq)]
enum Byte {
    Fill,
    Copy,
    Loaded,
    Stored,
    Advanced,
}

// The increment following the last byte must be representable too.
fn cursor_fits(bytes: ByteSpan) -> bool {
    bytes.last() < u32::from(u16::MAX)
}

struct Iteration {
    byte: Byte,
    decrement: Option<u16>,
}

impl Iteration {
    fn consume(&mut self, pc: u16, op: I) -> bool {
        match op {
            I::Nop => {}
            I::LoadIndirectFromA(IndirectAddress::HlIncrement) if self.byte == Byte::Fill => {
                self.byte = Byte::Advanced
            }
            I::LoadAFromIndirect(IndirectAddress::HlIncrement) if self.byte == Byte::Copy => {
                self.byte = Byte::Loaded
            }
            I::LoadIndirectFromA(IndirectAddress::De) if self.byte == Byte::Loaded => {
                self.byte = Byte::Stored
            }
            I::Increment16(Register16::De) if self.byte == Byte::Stored => {
                self.byte = Byte::Advanced
            }
            I::Decrement8(B) if self.decrement.is_none() => self.decrement = Some(pc),
            _ => return false,
        }
        true
    }

    fn complete(&self, flags: Option<Origin>) -> bool {
        self.byte == Byte::Advanced
            && self.decrement.is_some()
            && flags == self.decrement.map(Origin::FlagWrite)
    }
}

impl Proof {
    /// Check a fill from the routine entry through the NZ back edge.
    /// The exclusive end is the first instruction after that edge.
    /// No other path may enter the prefix or restart the setup.
    ///
    /// Setup loads HL and a nonzero B from immediates, and sets A to
    /// `value` by immediate load or self-XOR/SUB. Each iteration stores
    /// A through HL with postincrement and decrements B, in either order.
    /// The final increment must fit in 16 bits. The caller establishes
    /// the mapping, ordinary memory behavior and stack separation.
    /// See [the complete buffer example](Proof::verify_word_packing).
    pub fn verify_byte_fill(
        &self,
        interval: Range<u16>,
        head: u16,
        destination: ByteSpan,
        value: u8,
    ) -> Result<(), GuardError> {
        self.verify_entry_prefix(interval.clone())?;
        self.check_loop(&interval, head, destination)?;
        let (mut hl, mut count, mut initialized) = (None, None, false);
        for (&pc, (_, op)) in self.before.range(interval.start..head) {
            match *op {
                Some(I::Load16Immediate(Register16::Hl, n)) if hl.is_none() => {
                    hl = Some((pc, u32::from(n)))
                }
                Some(I::Load8Immediate(B, n)) if count.is_none() => count = Some((pc, n)),
                Some(I::Load8Immediate(A, _) | I::Alu8(Xor | Sub, A)) if !initialized => {
                    initialized = true
                }
                Some(I::Nop) => {}
                _ => return Err(Invalid(pc, "invalid byte fill setup")),
            }
        }
        let (pointer_site, base) = hl.ok_or(Invalid(interval.start, "missing fill destination"))?;
        let (count_site, n) = count.ok_or(Invalid(interval.start, "missing byte count"))?;
        // A zero byte counter would run 256 iterations. ByteSpan rejects
        // the empty extent, so it cannot justify any declared destination.
        if ByteSpan::new(base, u32::from(n)) != Some(destination) {
            let site = if base == destination.first() {
                count_site
            } else {
                pointer_site
            };
            return Err(Invalid(site, "unexpected byte fill destination or length"));
        }
        if !initialized
            || self.before(head).and_then(|f| f.register(ByteRegister::A))
                != Some(Origin::Constant(value))
        {
            return Err(Invalid(head, "unexpected byte fill value"));
        }
        // After k iterations: A = value, HL = destination.first() + k,
        // B = n - k. Exactly one store and one decrement precede the test.
        let next = self.counted_iteration(head, head..interval.end, Byte::Fill)?;
        if next != interval.end {
            return Err(Invalid(next, "unexpected instruction after byte fill"));
        }
        Ok(())
    }

    /// Check a single-entry interval from the first setup through the last
    /// NZ back edge, ending immediately after that edge. Each [CopyLoop]
    /// consumes the next part of `source`, with no gaps or unused bytes.
    ///
    /// The first setup initializes HL. Every setup initializes DE and B.
    /// Each iteration transfers one byte through A, advances both cursors
    /// and decrements B. All extents must be disjoint and even the final
    /// cursor increments must fit in 16 bits. The caller establishes the
    /// selected bank, ordinary memory behavior and separation from the stack.
    pub fn verify_byte_copies(
        &self,
        interval: Range<u16>,
        source: ByteSpan,
        loops: &[CopyLoop],
    ) -> Result<(), GuardError> {
        self.copies(interval, source, loops, None)
    }

    pub(super) fn copies(
        &self,
        interval: Range<u16>,
        source: ByteSpan,
        loops: &[CopyLoop],
        mapping: Option<&dyn Fn(u8) -> u8>,
    ) -> Result<(), GuardError> {
        self.verify_single_entry(interval.clone())?;
        let mut next = interval.start;
        if loops.is_empty() || !cursor_fits(source) {
            return Err(Invalid(next, "missing copy or wrapping source cursor"));
        }
        let mut cursor = source.first();
        for (i, copy) in loops.iter().enumerate() {
            let CopyLoop { head, destination } = *copy;
            self.check_loop(&(next..interval.end), head, destination)?;
            if destination.overlaps(source)
                || loops[..i]
                    .iter()
                    .any(|p| p.destination.overlaps(destination))
            {
                return Err(Invalid(head, "overlapping copy destination"));
            }
            let count = self.copy_setup(next..head, (i == 0).then_some(cursor), destination)?;
            // Invariant at the head for 0 <= k < count:
            // B = count - k, HL = cursor + k, DE = destination.first() + k.
            let (start, byte) = if let Some(expected) = mapping {
                (
                    self.mapped_store(head..interval.end, expected)?,
                    Byte::Loaded,
                )
            } else {
                (head, Byte::Copy)
            };
            next = self.counted_iteration(head, start..interval.end, byte)?;
            cursor += u32::from(count);
            if cursor > source.last() + 1 {
                return Err(Invalid(head, "copy exceeds source"));
            }
        }
        if next != interval.end || cursor != source.last() + 1 {
            return Err(Invalid(next, "incomplete copy interval or source coverage"));
        }
        Ok(())
    }

    pub(super) fn check_loop(
        &self,
        interval: &Range<u16>,
        head: u16,
        destination: ByteSpan,
    ) -> Result<(), GuardError> {
        if head <= interval.start || head >= interval.end || !self.before.contains_key(&head) {
            return Err(Invalid(head, "expected a loop head after its setup"));
        }
        if !cursor_fits(destination)
            || self.before.iter().any(|(&pc, (_, op))| {
                op.is_some_and(|op| {
                    ByteSpan::new(u32::from(pc), op.encoded_len() as u32)
                        .is_some_and(|code| code.overlaps(destination))
                })
            })
        {
            return Err(Invalid(head, "destination overlaps code or cursor wraps"));
        }
        Ok(())
    }

    fn copy_setup(
        &self,
        setup: Range<u16>,
        source: Option<u32>,
        destination: ByteSpan,
    ) -> Result<u8, GuardError> {
        let (mut hl, mut de, mut count) = (None, None, None);
        for (&pc, (_, op)) in self.before.range(setup.clone()) {
            match *op {
                Some(I::Load16Immediate(Register16::Hl, n)) if hl.is_none() => {
                    hl = Some(u32::from(n))
                }
                Some(I::Load16Immediate(Register16::De, n)) if de.is_none() => {
                    de = Some(u32::from(n))
                }
                Some(I::Load8Immediate(B, n)) if count.is_none() && n != 0 => count = Some(n),
                Some(I::Nop) => {}
                _ => return Err(Invalid(pc, "invalid byte copy setup")),
            }
        }
        if hl != source {
            return Err(Invalid(
                setup.start,
                "unexpected source cursor initialization",
            ));
        }
        let n = count.ok_or(Invalid(setup.start, "missing byte count"))?;
        if de.and_then(|base| ByteSpan::new(base, u32::from(n))) != Some(destination) {
            return Err(Invalid(
                setup.start,
                "unexpected byte copy destination or length",
            ));
        }
        Ok(n)
    }

    fn counted_iteration(
        &self,
        head: u16,
        body: Range<u16>,
        byte: Byte,
    ) -> Result<u16, GuardError> {
        // DEC B is independent of the data path. Only the copy path
        // loads A, and no other operation can change the zero flag.
        let unsupported = if byte == Byte::Fill {
            "unsupported byte fill step"
        } else {
            "unsupported byte copy step"
        };
        let mut iteration = Iteration {
            byte,
            decrement: None,
        };
        for (&pc, (frame, op)) in self.before.range(body.clone()) {
            let op = op.ok_or(Invalid(pc, "missing loop instruction"))?;
            if matches!(op, I::JumpRelativeIf(Nz, _) | I::JumpIf(Nz, _)) {
                if !iteration.complete(frame.flags()) || target(pc, &op) != Some(head) {
                    return Err(Invalid(pc, "invalid counted loop back edge"));
                }
                // The frame has already excluded wrapping instruction spans.
                return Ok(pc + op.encoded_len() as u16);
            }
            if !iteration.consume(pc, op) {
                return Err(Invalid(pc, unsupported));
            }
        }
        Err(Invalid(body.end, "missing counted loop back edge"))
    }
}
