//! Bit-exact low-first concatenation of words still live on the stack.

use super::{Frame, GuardError, Proof};
use ::sm83::{
    AluOperation, ByteOperand as B, IndirectAddress, Instruction as I, Register16,
    RotateShiftOperation, StackRegister,
};
use std::{collections::BTreeSet, ops::Range};

/// One input to [Proof::verify_word_packing], in output order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackedWord {
    /// Instruction address of the PUSH that still supplies both bytes.
    pub push: u16,
    /// Required source register pair of that PUSH.
    pub register: StackRegister,
    /// Number of low bits to consume, from one to sixteen.
    pub bits: u8,
}

/// A packing declaration, operation or output bit could not be verified.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PackingError {
    /// The checked instruction interval has a gap or an interior entry.
    #[error(transparent)]
    Interval(#[from] GuardError),
    /// Malformed input, unsupported instruction or wrong cursor at this PC.
    #[error("SM83 at {0:#06X}: {1}")]
    Invalid(u16, &'static str),
    /// Store PC, output byte and bit, expected SP-relative byte and bit.
    #[error("SM83 at {0:#06X}: packed byte {1} bit {2} must equal SP+{3} bit {4}")]
    Bit(u16, usize, u8, u16, u8),
}

use PackingError::Invalid;

// All expressions are ORs of independent stack bits. Once a bit includes
// two distinct sources, only masking it to zero can remove either one.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Bit {
    Zero,
    Input(u16, u8),
    Multiple,
}

impl Bit {
    fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Zero, x) | (x, Self::Zero) => x,
            (a, b) if a == b => a,
            _ => Self::Multiple,
        }
    }
}

type Byte = [Bit; 8];

#[derive(Default)]
struct Packer {
    a: Option<Byte>,
    b: Option<Byte>,
    c: Option<Byte>,
    written: usize,
    cursor: usize,
}

impl Packer {
    fn register(&mut self, pc: u16, operand: B) -> Result<&mut Option<Byte>, PackingError> {
        match operand {
            B::A => Ok(&mut self.a),
            B::B => Ok(&mut self.b),
            B::C => Ok(&mut self.c),
            _ => Err(Invalid(pc, "expected A, B or C")),
        }
    }

    fn read(&mut self, pc: u16, operand: B) -> Result<Byte, PackingError> {
        self.register(pc, operand)?
            .ok_or(Invalid(pc, "unproved register input"))
    }

    fn step(
        &mut self,
        pc: u16,
        frame: &Frame,
        op: I,
        expected: &[(u16, u8)],
    ) -> Result<(), PackingError> {
        match op {
            I::Nop | I::LoadHlFromSpPlus(_) | I::Increment16(Register16::Hl) => {}
            I::Load8(dst, src) => {
                let byte = if src == B::IndirectHl {
                    let offset = frame
                        .hl_stack_offset()
                        .ok_or(Invalid(pc, "expected an SP-relative load"))?;
                    std::array::from_fn(|n| Bit::Input(offset, n as u8))
                } else {
                    self.read(pc, src)?
                };
                *self.register(pc, dst)? = Some(byte);
            }
            I::AluImmediate(AluOperation::And, mask) => {
                let mut a = self.read(pc, B::A)?;
                for (n, bit) in a.iter_mut().enumerate() {
                    if mask & (1 << n) == 0 {
                        *bit = Bit::Zero;
                    }
                }
                self.a = Some(a);
            }
            I::RotateShift(RotateShiftOperation::Swap, reg) => {
                let mut byte = self.read(pc, reg)?;
                byte.rotate_left(4);
                *self.register(pc, reg)? = Some(byte);
            }
            I::Alu8(AluOperation::Or, reg) => {
                let mut a = self.read(pc, B::A)?;
                for (bit, src) in a.iter_mut().zip(self.read(pc, reg)?) {
                    *bit = bit.or(src);
                }
                self.a = Some(a);
            }
            I::LoadIndirectFromA(IndirectAddress::De) => {
                if self.cursor != self.written || self.cursor >= expected.len() / 8 {
                    return Err(Invalid(pc, "unexpected packed store"));
                }
                for (i, bit) in self.read(pc, B::A)?.into_iter().enumerate() {
                    let (offset, source) = expected[self.cursor * 8 + i];
                    if bit != Bit::Input(offset, source) {
                        return Err(PackingError::Bit(pc, self.cursor, i as u8, offset, source));
                    }
                }
                self.written += 1;
            }
            I::Increment16(Register16::De) if self.cursor < self.written => self.cursor += 1,
            _ => return Err(Invalid(pc, "unsupported packing operation or cursor step")),
        }
        Ok(())
    }
}

impl Proof {
    /// Check the little-endian concatenation of low word bits in a contiguous
    /// straight-line interval. Each store through DE must emit the next byte
    /// and DE must advance exactly once per byte. Assume disjoint, writable
    /// space and a nonwrapping cursor. The number of bits must be a nonzero
    /// multiple of eight, with distinct live PUSH sites.
    ///
    /// Symbolic inputs include *all* bits of each stack byte, independent of
    /// its value. Supports SP-relative HL reads, INC HL, copies among A/B/C,
    /// SWAP, immediate AND, register OR and NOP. The result is conditional
    /// on entering the interval. It does not verify the initial DE, selection
    /// of input values before the pushes, later stores or loop trip count.
    ///
    /// # Example
    ///
    /// Check a [fill](Proof::verify_byte_fill), the destination in DE and
    /// two four-bit fields. The two failing cases distinguish a bad
    /// length from a bit leaking into a neighboring field.
    ///
    #[doc = concat!("```rust\n", include_str!("../../../examples/checked_sm83_buffer.rs"), "\n```")]
    pub fn verify_word_packing(
        &self,
        interval: Range<u16>,
        words: &[PackedWord],
    ) -> Result<(), PackingError> {
        self.verify_single_entry(interval.clone())?;
        let start = interval.start;
        let entry = self.before(start).ok_or(Invalid(start, "missing frame"))?;
        let mut seen = BTreeSet::new();
        let mut expected = Vec::new();
        for &PackedWord {
            push,
            register,
            bits,
        } in words
        {
            if !(1..=16).contains(&bits) || !seen.insert(push) {
                return Err(Invalid(push, "invalid bit width or duplicate push"));
            }
            let (prior, op) = self
                .before
                .get(&push)
                .ok_or(Invalid(push, "missing push"))?;
            if *op != Some(I::Push(register)) {
                return Err(Invalid(push, "wrong packed word register"));
            }
            let offset = entry
                .pushed_word(push, prior.depth())
                .ok_or(Invalid(push, "packed word is not live"))?;
            expected.extend((0..bits).map(|bit| (offset + u16::from(bit / 8), bit % 8)));
        }
        if expected.is_empty() || !expected.len().is_multiple_of(8) {
            return Err(Invalid(start, "expected a whole number of packed bytes"));
        }
        let mut packer = Packer::default();
        for (&pc, (frame, op)) in self.before.range(interval.clone()) {
            packer.step(
                pc,
                frame,
                op.ok_or(Invalid(pc, "missing instruction"))?,
                &expected,
            )?;
        }
        if packer.cursor != expected.len() / 8 || packer.written != packer.cursor {
            return Err(Invalid(interval.end, "incomplete packed output or cursor"));
        }
        Ok(())
    }
}
