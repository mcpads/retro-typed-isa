//! Motorola M68000 PRM §2.4, Fig. 2-3, Bcc, DBcc, MOVE and MOVEM.
//! Nonzero scale/full fields are outside the original profile. Rejection
//! here does not imply a hardware exception on an original MC68000.
use super::{check, reject, unencodable};
use m68000::{
    AddressRegister::{self, *},
    AddressSize, BranchDisplacement as Disp, BranchKind as Kind, CodeLocation,
    Condition::{self, *},
    DataRegister::{self, *},
    EffectiveAddress as Ea, Immediate, IndexRegister, IndexSize, Instruction as I, Mc68000,
    MoveMultipleDirection::*,
    OperandSize as Size, Register, RegisterMask,
};
const PC: CodeLocation = CodeLocation::new(0x1000);
const D: [DataRegister; 8] = [D0, D1, D2, D3, D4, D5, D6, D7];
const A: [AddressRegister; 8] = [A0, A1, A2, A3, A4, A5, A6, A7];
const CONDITIONS: [Condition; 16] = [
    True,
    False,
    High,
    LowOrSame,
    CarryClear,
    CarrySet,
    NotEqual,
    Equal,
    OverflowClear,
    OverflowSet,
    Plus,
    Minus,
    GreaterOrEqual,
    LessThan,
    GreaterThan,
    LessOrEqual,
];

fn words(op: u16, extension: u16) -> [u8; 4] {
    let [a, b] = op.to_be_bytes();
    let [c, d] = extension.to_be_bytes();
    [a, b, c, d]
}

fn reg(n: usize) -> Register {
    if n < 8 {
        Register::Data(D[n])
    } else {
        Register::Address(A[n - 8])
    }
}

#[test]
fn brief_index_extension_fields() {
    for ext in 0..=u16::MAX {
        let index = IndexRegister {
            register: reg(usize::from(ext >> 12)),
            size: if ext & 0x800 == 0 {
                IndexSize::Word
            } else {
                IndexSize::Long
            },
        };
        let displacement = ext as i8;
        for (op, size) in [
            (0x1000, Size::Byte),
            (0x2000, Size::Long),
            (0x3000, Size::Word),
        ] {
            let verify = |op, source, destination| {
                let raw = words(op, ext);
                if ext & 0x0700 != 0 {
                    reject::<Mc68000>(PC, &raw);
                } else {
                    check::<Mc68000>(
                        PC,
                        &raw,
                        I::Move {
                            size,
                            source,
                            destination,
                        },
                    );
                }
            };
            verify(
                op | 0x003b,
                Ea::ProgramCounterIndex {
                    index,
                    displacement,
                },
                Ea::DataRegister(D0),
            );
            for (r, register) in (0..).zip(A) {
                let ea = Ea::AddressIndex {
                    register,
                    index,
                    displacement,
                };
                verify(op | 0x30 | r, ea, Ea::DataRegister(D0));
                verify(op | 0x180 | (r << 9), Ea::DataRegister(D0), ea);
            }
        }
    }
}

#[test]
pub(crate) fn full_movem_masks() {
    for mask in 0..=u16::MAX {
        let mut registers = RegisterMask::EMPTY;
        let mut reversed = 0;
        for n in 0..16 {
            if mask & (1 << n) != 0 {
                registers.insert(reg(n));
                reversed |= 1 << (15 - n);
            }
            assert_eq!(registers.contains(reg(n)), mask & (1 << n) != 0);
        }
        assert_eq!(registers.bits(), mask);
        for (s, size) in [(0, AddressSize::Word), (0x40, AddressSize::Long)] {
            for (n, r) in (0..).zip(A) {
                for (op, direction, effective_address, extension) in [
                    (0x4890, RegistersToMemory, Ea::AddressIndirect(r), mask),
                    (
                        0x48a0,
                        RegistersToMemory,
                        Ea::AddressPredecrement(r),
                        reversed,
                    ),
                    (0x4c90, MemoryToRegisters, Ea::AddressIndirect(r), mask),
                    (0x4c98, MemoryToRegisters, Ea::AddressPostincrement(r), mask),
                ] {
                    check::<Mc68000>(
                        PC,
                        &words(op | s | n, extension),
                        I::MoveMultiple {
                            size,
                            direction,
                            registers,
                            effective_address,
                        },
                    );
                }
            }
        }
    }
}

#[test]
fn condition_and_displacement_fields() {
    for (cc, condition) in (0u16..).zip(CONDITIONS) {
        let kind = match condition {
            True => Kind::Always,
            False => Kind::Subroutine,
            _ => Kind::Conditional(condition),
        };
        let op = 0x6000 | (cc << 8);
        let branch = |kind, displacement| I::Branch { kind, displacement };
        unencodable::<Mc68000>(PC, branch(kind, Disp::Byte(0)));
        if cc < 2 {
            unencodable::<Mc68000>(PC, branch(Kind::Conditional(condition), Disp::Word(4)));
        }
        reject::<Mc68000>(PC, &op.to_be_bytes());
        // On 68000 FF is a byte -1, not a long extension selector.
        for b in 1..=255u16 {
            check::<Mc68000>(
                PC,
                &(op | b).to_be_bytes(),
                branch(kind, Disp::Byte(b as i8)),
            );
        }
        for d in 0..=u16::MAX {
            check::<Mc68000>(PC, &words(op, d), branch(kind, Disp::Word(d as i16)));
            for (n, register) in (0..).zip(D) {
                check::<Mc68000>(
                    PC,
                    &words(0x50c8 | (cc << 8) | n, d),
                    I::DecrementBranch {
                        condition,
                        register,
                        displacement: d as i16,
                    },
                );
            }
        }
    }
}

#[test]
fn immediate_extension_padding() {
    for ext in 0..=u16::MAX {
        for (op, i) in [
            (0x003c, I::OrImmediateToConditionCode(ext as u8)),
            (0x023c, I::AndImmediateToConditionCode(ext as u8)),
            (0x0a3c, I::ExclusiveOrImmediateToConditionCode(ext as u8)),
            (
                0x103c,
                I::Move {
                    size: Size::Byte,
                    source: Ea::Immediate(Immediate::Byte(ext as u8)),
                    destination: Ea::DataRegister(D0),
                },
            ),
        ] {
            let raw = words(op, ext);
            if ext > 255 {
                reject::<Mc68000>(PC, &raw);
            } else {
                check::<Mc68000>(PC, &raw, i);
            }
        }
        check::<Mc68000>(
            PC,
            &words(0x303c, ext),
            I::Move {
                size: Size::Word,
                source: Ea::Immediate(Immediate::Word(ext)),
                destination: Ea::DataRegister(D0),
            },
        );
    }
}
