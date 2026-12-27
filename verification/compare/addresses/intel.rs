//! Intel 80386 PRM §§16.2, 16.4 and CALL, Jcc, JMP, LOOP.
//! A 67 prefix changes address size. Only 66 switches the width of
//! the taken offset. Stack size is selected separately by SS.
use super::{Rows, bit_cases, placed, transfer};
use i386::{
    AddressSize, AnalysisPoint as At, CodeLocation, CodeMode, Condition, DecodeError, EncodeError,
    GeneralRegister, I386Code16, I386Code32, Instruction, InterruptState, Location, LoopCondition,
    Operand, Operation as Op, Prefix, PrefixSequence, Register16, Register32,
    RelativeDisplacement as D,
};
use typed_isa_core::{AccessKind, AccessOccurrence, TypedIsa};

const CS: u16 = 0x91ab;

struct Form<'a> {
    mode: CodeMode,
    prefixes: &'a [u8],
    opcode: &'a [u8],
    operation: Op,
    operand_bits: u32,
    field_bits: u32,
}

impl Form<'_> {
    fn len(&self) -> usize {
        self.prefixes.len() + self.opcode.len() + self.field_bits as usize / 8
    }

    fn check(&self, rows: &mut Rows, pc: u32, raw: u32) {
        let c = rows.read_as("i386", (u64::from(CS) << 32) | u64::from(pc), raw);
        let d = match self.field_bits {
            8 => D::Byte(c.offset.try_into().unwrap()),
            16 => D::Word(c.offset.try_into().unwrap()),
            32 => D::Doubleword(c.offset),
            _ => unreachable!(),
        };
        let prefixes = self
            .prefixes
            .iter()
            .map(|b| match b {
                0x66 => Prefix::OperandSizeOverride,
                0x67 => Prefix::AddressSizeOverride,
                _ => unreachable!(),
            })
            .collect();
        let op = Instruction::new(
            self.mode,
            PrefixSequence::new(prefixes).unwrap(),
            self.operation,
            vec![Operand::Relative(d)],
        )
        .unwrap();
        let len = self.len();
        let mut encoded = [0; 8];
        let start = self.prefixes.len();
        let end = start + self.opcode.len();
        encoded[..start].copy_from_slice(self.prefixes);
        encoded[start..end].copy_from_slice(self.opcode);
        encoded[end..len].copy_from_slice(&raw.to_le_bytes()[..len - end]);
        assert_eq!(encoded, c.word.to_le_bytes());
        let b = &encoded[..len];
        let code16 = self.mode == CodeMode::Code16;
        let location = CodeLocation::new(CS, pc);
        let Some(dest) = c.target else {
            let decode = if code16 {
                I386Code16::decode_one(b, &location)
            } else {
                I386Code32::decode_one(b, &location)
            };
            assert_eq!(
                decode.unwrap_err(),
                DecodeError::LocationOverflow {
                    location,
                    mode: self.mode
                }
            );
            let encode = if code16 {
                I386Code16::encode_one(&op, &location)
            } else {
                I386Code32::encode_one(&op, &location)
            };
            assert_eq!(
                encode.unwrap_err(),
                EncodeError::LocationOverflow {
                    location,
                    mode: self.mode
                }
            );
            return;
        };
        let stack = if code16 {
            AddressSize::Bits32
        } else {
            AddressSize::Bits16
        };
        let at = At::new(location, InterruptState::EnableAfterNextInstruction, stack);
        let facts = if code16 {
            placed::<I386Code16>(&at, b, op)
        } else {
            placed::<I386Code32>(&at, b, op)
        };
        if matches!(self.operation, Op::Loop(_)) {
            let counter = if code16 ^ self.prefixes.contains(&0x67) {
                GeneralRegister::Word(Register16::Cx)
            } else {
                GeneralRegister::Doubleword(Register32::Ecx)
            };
            let uses = facts
                .location_accesses
                .iter()
                .filter(|a| matches!(a.location, Location::GeneralRegister(_)));
            assert_eq!(uses.clone().count(), 2);
            for kind in [AccessKind::Read, AccessKind::Write] {
                assert!(uses.clone().any(|a| {
                    a.location == Location::GeneralRegister(counter)
                        && a.kind == kind
                        && a.occurrence == AccessOccurrence::Always
                }));
            }
        }
        let point = |off| At::new(CodeLocation::new(CS, off), InterruptState::Enabled, stack);
        let mask = u32::MAX >> (32 - self.operand_bits);
        assert_eq!(dest >> self.operand_bits, u64::from(CS));
        let target = point(dest as u32 & mask);
        let next = pc.wrapping_add(len as u32);
        let conditional = matches!(self.operation, Op::ConditionalJump(_) | Op::Loop(_));
        transfer(
            facts.control_flow,
            target,
            conditional.then_some(point(if code16 { next & 0xffff } else { next })),
            (self.operation == Op::Call).then_some(point(next & mask)),
            None,
        );
    }

    fn compare(&self, rows: &mut Rows) {
        let last = 0x10000 - self.len() as u32;
        let mut pcs = vec![0, 0x8000, last, last + 1, 0x10000];
        if self.mode == CodeMode::Code32 {
            let end = u32::MAX - (self.len() as u32 - 1);
            pcs.extend([0x7fff_fffd, end, end + 1]);
        }
        for pc in pcs {
            if self.field_bits == 8 {
                for raw in 0..256 {
                    self.check(rows, pc, raw);
                }
            } else if self.mode == CodeMode::Code32
                && self.prefixes == [0x66]
                && self.operation == Op::Call
                && pc == last
            {
                for raw in 0..=0xffff {
                    self.check(rows, pc, raw);
                }
            } else {
                for raw in bit_cases(self.field_bits) {
                    self.check(rows, pc, raw);
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for mode in [CodeMode::Code16, CodeMode::Code32] {
        for prefixes in [&[][..], &[0x66], &[0x67], &[0x66, 0x67], &[0x67, 0x66]] {
            let wide = (mode == CodeMode::Code32) ^ prefixes.contains(&0x66);
            let operand_bits = if wide { 32 } else { 16 };
            let jne = Op::ConditionalJump(Condition::NotEqual);
            for (opcode, operation, field_bits) in [
                (&[0x75][..], jne, 8),
                (&[0xeb], Op::Jump, 8),
                (&[0xe2], Op::Loop(LoopCondition::Always), 8),
                (&[0xe8], Op::Call, operand_bits),
                (&[0xe9], Op::Jump, operand_bits),
                (&[0x0f, 0x85], jne, operand_bits),
            ] {
                Form {
                    mode,
                    prefixes,
                    opcode,
                    operation,
                    operand_bits,
                    field_bits,
                }
                .compare(rows);
            }
        }
    }
}
