//! Induction over an explicitly declared sequence of forward byte copies.

use super::{GuardError, Origin, Proof, guard::target};
use crate::ByteSpan;
use ::sm83::{ByteOperand::B, Condition::Nz, IndirectAddress, Instruction as I, Register16};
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

impl Proof {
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
        self.verify_single_entry(interval.clone())?;
        let mut next = interval.start;
        if loops.is_empty() || source.last() >= u32::from(u16::MAX) {
            return Err(Invalid(next, "missing copy or wrapping source cursor"));
        }
        let mut cursor = source.first();
        for (i, copy) in loops.iter().enumerate() {
            let CopyLoop { head, destination } = *copy;
            if head <= next || head >= interval.end || !self.before.contains_key(&head) {
                return Err(Invalid(head, "expected a loop head after its setup"));
            }
            if destination.last() >= u32::from(u16::MAX)
                || destination.overlaps(source)
                || loops[..i]
                    .iter()
                    .any(|p| p.destination.overlaps(destination))
                || self.before.iter().any(|(&pc, (_, op))| {
                    op.is_some_and(|op| {
                        ByteSpan::new(u32::from(pc), op.encoded_len() as u32)
                            .is_some_and(|code| code.overlaps(destination))
                    })
                })
            {
                return Err(Invalid(head, "overlapping or wrapping copy destination"));
            }
            let count = self.copy_setup(next..head, (i == 0).then_some(cursor), destination)?;
            // Invariant at the head for 0 <= k < count:
            // B = count - k, HL = cursor + k, DE = destination.first() + k.
            next = self.copy_iteration(head..interval.end)?;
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

    fn copy_iteration(&self, body: Range<u16>) -> Result<u16, GuardError> {
        // DEC B is independent of the data path. No other operation here
        // can alter A between load and store, or change the zero flag.
        #[derive(PartialEq)]
        enum Byte {
            Empty,
            Loaded,
            Stored,
            Advanced,
        }
        let mut byte = Byte::Empty;
        let mut decrement = None;
        for (&pc, (frame, op)) in self.before.range(body.clone()) {
            let op = op.ok_or(Invalid(pc, "missing copy instruction"))?;
            match op {
                I::Nop => {}
                I::LoadAFromIndirect(IndirectAddress::HlIncrement) if byte == Byte::Empty => {
                    byte = Byte::Loaded
                }
                I::LoadIndirectFromA(IndirectAddress::De) if byte == Byte::Loaded => {
                    byte = Byte::Stored
                }
                I::Increment16(Register16::De) if byte == Byte::Stored => byte = Byte::Advanced,
                I::Decrement8(B) if decrement.is_none() => decrement = Some(pc),
                I::JumpRelativeIf(Nz, _) | I::JumpIf(Nz, _) => {
                    if byte != Byte::Advanced
                        || decrement.is_none()
                        || frame.flags() != decrement.map(Origin::FlagWrite)
                        || target(pc, &op) != Some(body.start)
                    {
                        return Err(Invalid(pc, "invalid counted copy back edge"));
                    }
                    // The frame has already excluded wrapping instruction spans.
                    return Ok(pc + op.encoded_len() as u16);
                }
                _ => return Err(Invalid(pc, "unsupported byte copy step")),
            }
        }
        Err(Invalid(body.end, "missing counted copy back edge"))
    }
}
