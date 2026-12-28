//! Motorola PRM §2.4 and §4 instruction diagrams. Apply extension
//! words to the independently enumerated operand shapes. This also
//! checks their order when both operands contribute extensions.
use super::*;
use crate::pair::{check, reject};
use m68000::{BranchDisplacement as Disp, CodeLocation, Mc68000};

const PC: CodeLocation = CodeLocation::new(0x1000);

struct Tail<'a>(&'a [u16]);

impl Tail<'_> {
    fn word(&mut self) -> u16 {
        let (first, rest) = self.0.split_first().expect("missing manual extension");
        self.0 = rest;
        *first
    }

    fn long(&mut self) -> u32 {
        u32::from(self.word()) * 65536 + u32::from(self.word())
    }

    fn byte(&mut self) -> Option<u8> {
        self.word().try_into().ok()
    }

    fn immediate(&mut self, value: &mut Immediate) -> Option<()> {
        match value {
            Immediate::Byte(v) => *v = self.byte()?,
            Immediate::Word(v) => *v = self.word(),
            Immediate::Long(v) => *v = self.long(),
        }
        Some(())
    }

    fn address(&mut self, operand: &mut Ea) -> Option<()> {
        match operand {
            Ea::AddressDisplacement { displacement, .. }
            | Ea::ProgramCounterDisplacement(displacement) => *displacement = self.word() as i16,
            Ea::AbsoluteWord(v) => *v = self.word(),
            Ea::AbsoluteLong(v) => *v = self.long(),
            Ea::Immediate(imm) => self.immediate(imm)?,
            Ea::AddressIndex {
                index,
                displacement,
                ..
            }
            | Ea::ProgramCounterIndex {
                index,
                displacement,
            } => {
                let w = self.word();
                // The profile admits original brief format only.
                if w & 0x0700 != 0 {
                    return None;
                }
                let r = usize::from((w / 4096) % 8);
                index.register = if w < 32768 {
                    Register::Data(D[r])
                } else {
                    Register::Address(A[r])
                };
                index.size = if w & 0x0800 == 0 {
                    IndexSize::Word
                } else {
                    IndexSize::Long
                };
                *displacement = w as i8;
            }
            Ea::DataRegister(_)
            | Ea::AddressRegister(_)
            | Ea::AddressIndirect(_)
            | Ea::AddressPostincrement(_)
            | Ea::AddressPredecrement(_) => {}
        }
        Some(())
    }

    fn fill(mut self, mut typed: I) -> Option<I> {
        use I::*;
        match &mut typed {
            Add {
                effective_address, ..
            }
            | Subtract {
                effective_address, ..
            }
            | And {
                effective_address, ..
            }
            | Or {
                effective_address, ..
            } => self.address(effective_address)?,
            AddAddress { source, .. }
            | SubtractAddress { source, .. }
            | Compare { source, .. }
            | CompareAddress { source, .. }
            | Check { source, .. }
            | Divide { source, .. }
            | Multiply { source, .. }
            | LoadEffectiveAddress { source, .. }
            | MoveAddress { source, .. }
            | MoveToConditionCode { source }
            | MoveToStatus { source }
            | PushEffectiveAddress { source }
            | Test { source, .. } => self.address(source)?,
            AddQuick { destination, .. }
            | SubtractQuick { destination, .. }
            | Clear { destination, .. }
            | ExclusiveOr { destination, .. }
            | ShiftMemory { destination, .. }
            | MoveFromStatus { destination }
            | NegateDecimal { destination }
            | Negate { destination, .. }
            | NegateExtend { destination, .. }
            | Not { destination, .. }
            | SetCondition { destination, .. }
            | TestAndSet { destination } => self.address(destination)?,
            Jump { target } | JumpSubroutine { target } => self.address(target)?,
            AddImmediate {
                immediate,
                destination,
                ..
            }
            | SubtractImmediate {
                immediate,
                destination,
                ..
            }
            | CompareImmediate {
                immediate,
                destination,
                ..
            }
            | AndImmediate {
                immediate,
                destination,
                ..
            }
            | OrImmediate {
                immediate,
                destination,
                ..
            }
            | ExclusiveOrImmediate {
                immediate,
                destination,
                ..
            } => {
                self.immediate(immediate)?;
                self.address(destination)?;
            }
            Bit {
                bit_number,
                destination,
                ..
            } => {
                if let BitNumber::Immediate(n) = bit_number {
                    *n = self.byte()?;
                }
                self.address(destination)?;
            }
            Move {
                source,
                destination,
                ..
            } => {
                self.address(source)?;
                self.address(destination)?;
            }
            MoveMultiple {
                registers,
                effective_address,
                ..
            } => {
                let raw = self.word();
                *registers = RegisterMask::from_bits(
                    if matches!(effective_address, Ea::AddressPredecrement(_)) {
                        raw.reverse_bits()
                    } else {
                        raw
                    },
                );
                self.address(effective_address)?;
            }
            OrImmediateToConditionCode(v)
            | AndImmediateToConditionCode(v)
            | ExclusiveOrImmediateToConditionCode(v) => *v = self.byte()?,
            Stop { status: v }
            | OrImmediateToStatus(v)
            | AndImmediateToStatus(v)
            | ExclusiveOrImmediateToStatus(v) => *v = self.word(),
            DecrementBranch { displacement, .. }
            | Link { displacement, .. }
            | MovePeripheral { displacement, .. }
            | Branch {
                displacement: Disp::Word(displacement),
                ..
            } => *displacement = self.word() as i16,
            _ => {}
        }
        assert!(self.0.is_empty(), "unassigned extension for {typed:?}");
        Some(typed)
    }
}

pub(crate) fn verify(full: bool) {
    let mut seen = [false; 65536];
    let mut positions = [0u32; 4];
    pairs(|word, tail, typed| {
        assert!(
            !std::mem::replace(&mut seen[usize::from(word)], true),
            "duplicate {word:04x}"
        );
        let mut raw = [0u8; 10];
        let bytes = &mut raw[..2 + tail.len() * 2];
        for (part, field) in bytes
            .chunks_exact_mut(2)
            .zip(std::iter::once(&word).chain(tail))
        {
            part.copy_from_slice(&field.to_be_bytes());
        }
        assert_eq!(Tail(tail).fill(typed), Some(typed), "{word:04x}");
        check::<Mc68000>(PC, bytes, typed);
        let mut extensions = [0u16; 4];
        let fields = &mut extensions[..tail.len()];
        fields.copy_from_slice(tail);
        for (position, &current) in tail.iter().enumerate() {
            positions[position] += 1;
            let offset = 2 + position * 2;
            let verify = |n: u16| {
                fields[position] = n;
                bytes[offset..offset + 2].copy_from_slice(&n.to_be_bytes());
                if let Some(expected) = Tail(fields).fill(typed) {
                    check::<Mc68000>(PC, bytes, expected);
                } else {
                    reject::<Mc68000>(PC, bytes);
                }
            };
            if full {
                (0..=u16::MAX).for_each(verify);
            } else {
                [0, 1, 0xff, 0x100, 0x7fff, 0x8000, 0xf880, 0xffff]
                    .into_iter()
                    .for_each(verify);
            }
            fields[position] = current;
            bytes[offset..offset + 2].copy_from_slice(&current.to_be_bytes());
        }
    });
    assert_eq!(seen.into_iter().filter(|&v| v).count(), 45_816);
    assert_eq!(positions, [16_169, 2_591, 259, 10]);
}
