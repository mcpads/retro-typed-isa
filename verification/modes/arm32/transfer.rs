//! ARM DDI 0100I A5.2–3 and A4 transfer entries, including the
//! pre-v6 write-back hazards. Register offsets are runtime values.
use super::*;
use arm7tdmi::{
    AddressOffset, AddressingMode2, AddressingMode3, HalfwordOffset,
    HalfwordTransferKind::*,
    ImmediateShift::*,
    IndexMode::{self, *},
    TransferWidth::*,
};
use typed_isa_core::TypedIsa;

const INDEX: [(u32, IndexMode); 4] = [
    (0, PostIndexed),
    (0x0020_0000, PostIndexedUser),
    (0x0100_0000, Offset),
    (0x0120_0000, PreIndexed),
];

#[test]
fn swp_register_overlaps() {
    for n in 0..16 {
        for d in 0..16 {
            for m in 0..16 {
                for (word, width) in [(0xe100_0090, Word), (0xe140_0090, Byte)] {
                    both(
                        word | n << 16 | d << 12 | m,
                        A::Swap {
                            condition: Always,
                            width,
                            base: reg(n),
                            destination: reg(d),
                            source: reg(m),
                        },
                        d < 15 && m < 15 && n < 15 && n != d && n != m,
                    );
                }
            }
        }
    }
}

#[test]
fn single_transfer_offsets() {
    for (pw, index) in INDEX {
        for n in 0..16 {
            for d in 0..16 {
                for (u, add) in [(0, false), (0x0080_0000, true)] {
                    for (op, width, load) in [
                        (0, Word, false),
                        (0x0010_0000, Word, true),
                        (0x0040_0000, Byte, false),
                        (0x0050_0000, Byte, true),
                    ] {
                        let word = 0xe400_0000 | pw | n << 16 | d << 12 | u | op;
                        let write = index != Offset;
                        let ok = (!write || (n != 15 && n != d))
                            && (d != 15 || (width == Word && (!load || index != PostIndexedUser)));
                        let transfer = |offset| A::SingleTransfer {
                            condition: Always,
                            load,
                            width,
                            register: reg(d),
                            address: AddressingMode2 {
                                base: reg(n),
                                offset,
                                add,
                                index,
                            },
                        };
                        for i in 0..4096 {
                            let aligned = !(n == 15 && d == 15 && load && i % 4 != 0);
                            both(
                                word | i,
                                transfer(AddressOffset::Immediate(i as u16)),
                                ok && aligned,
                            );
                        }
                        for amount in 0u8..32 {
                            let shift = if amount == 0 { 32 } else { amount };
                            for (kind, shift) in (0u32..).zip([
                                LogicalLeft(amount),
                                LogicalRight(shift),
                                ArithmeticRight(shift),
                                if amount == 0 {
                                    RotateRightExtended
                                } else {
                                    RotateRight(amount)
                                },
                            ]) {
                                for m in 0..16 {
                                    let offset = AddressOffset::Register {
                                        register: reg(m),
                                        shift,
                                    };
                                    both(
                                        word | 0x0200_0000 | u32::from(amount) << 7 | kind << 5 | m,
                                        transfer(offset),
                                        ok && m < 15 && (!write || m != n),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn extra_transfer_offsets() {
    for (pw, index) in INDEX {
        for n in 0..16 {
            for d in 0..16 {
                for (u, add) in [(0, false), (0x0080_0000, true)] {
                    let word = 0xe000_0000 | pw | n << 16 | d << 12 | u;
                    let write = index != Offset;
                    let address_ok = index != PostIndexedUser && (!write || n != 15);
                    let case = |bits, offset, index_reg: Option<u32>, literal: u32| {
                        let address = AddressingMode3 {
                            base: reg(n),
                            offset,
                            add,
                            index,
                        };
                        let address_ok =
                            address_ok && index_reg != Some(15) && (!write || index_reg != Some(n));
                        for (op, kind, load) in [
                            (0xb0, UnsignedHalfword, false),
                            (0x0010_00b0, UnsignedHalfword, true),
                            (0x0010_00d0, SignedByte, true),
                            (0x0010_00f0, SignedHalfword, true),
                        ] {
                            let aligned = kind == SignedByte || literal % 2 == 0;
                            let ok = address_ok && d < 15 && (!write || d != n) && aligned;
                            both(
                                word | op | bits,
                                A::HalfwordTransfer {
                                    condition: Always,
                                    load,
                                    kind,
                                    register: reg(d),
                                    address,
                                },
                                ok,
                            );
                        }
                        for (op, load) in [(0xd0, true), (0xf0, false)] {
                            let in_pair = |r| r == d || r == d + 1;
                            let valid = address_ok
                                && d < 14
                                && d % 2 == 0
                                && literal % 4 == 0
                                && (!write || !in_pair(n))
                                && (!load || !index_reg.is_some_and(in_pair));
                            let i = B::DoublewordTransfer {
                                condition: Always,
                                load,
                                first_register: reg(d),
                                address,
                            };
                            let code: u32 = word | op | bits;
                            if valid && n == 15 && index_reg.is_none() {
                                // Literal alignment changes between the two ARM
                                // placements. A legal unplaced form needs
                                // at least one aligned placement.
                                let bytes = code.to_le_bytes();
                                reject::<V4>(PC, &bytes);
                                let good = PC + literal % 8;
                                let bad = good ^ 4;
                                assert!(V5::form(&i).is_ok());
                                check::<V5>(good, &bytes, i);
                                reject::<V5>(bad, &bytes);
                                assert!(V5::encode_one(&i, &bad).is_err());
                            } else {
                                extension(code, i, valid);
                            }
                        }
                    };
                    for m in 0..16 {
                        case(m, HalfwordOffset::Register(reg(m)), Some(m), 0);
                    }
                    // At PC=04000000, PC+8 is aligned to eight. Only a
                    // literal PC base has a statically known alignment.
                    for i in 0u32..256 {
                        case(
                            0x0040_0000 | (i & 0xf0) << 4 | (i & 15),
                            HalfwordOffset::Immediate(i as u8),
                            None,
                            if n == 15 { i } else { 0 },
                        );
                    }
                }
            }
        }
    }
}

// A4.1.33 and .37. MCRR/MRRC take a four-bit coprocessor opcode.
// The core registers are ordered Rd then Rn and must be different.
#[test]
fn coprocessor_double_register_fields() {
    use arm7tdmi::{Coprocessor, CoprocessorOpcode, CoprocessorRegister};
    for (c, condition) in (0u32..).zip(CONDITIONS) {
        for load in [false, true] {
            for bits in 0u32..=0x000f_ffff {
                let word = (c << 28) | 0x0c40_0000 | u32::from(load) << 20 | bits;
                let rd = (bits >> 12) & 15;
                let rn = bits >> 16;
                extension(
                    word,
                    B::CoprocessorDoubleRegisterTransfer {
                        condition,
                        load,
                        coprocessor: Coprocessor::new(((bits >> 8) & 15) as u8).unwrap(),
                        opcode: CoprocessorOpcode::new(((bits >> 4) & 15) as u8).unwrap(),
                        first_arm_register: reg(rd),
                        second_arm_register: reg(rn),
                        coprocessor_register: CoprocessorRegister::new((bits & 15) as u8).unwrap(),
                    },
                    rd != 15 && rn != 15 && rd != rn,
                );
            }
        }
    }
}
