//! Motorola M68000 Family Programmer's Reference Manual, §4.
use super::check;
use m68000::{
    AddressRegister::{self, *},
    AddressSize, BitNumber, BitOperation, CodeLocation,
    DataRegister::{self, *},
    DivisionSign, EffectiveAddress as Ea, Immediate, IndexRegister, IndexSize, Instruction as I,
    Mc68000, MoveMultipleDirection as Multiple, MovePeripheralDirection as Peripheral,
    MultiplicationSign, OperandSize as Size, Register, RegisterMask, RegisterPair, ShiftCount,
    ShiftDirection, ShiftOperation,
};

const D: [DataRegister; 8] = [D0, D1, D2, D3, D4, D5, D6, D7];
const A: [AddressRegister; 8] = [A0, A1, A2, A3, A4, A5, A6, A7];

fn pair(word: u16, extensions: &[u16], insn: I) {
    let bytes: Vec<_> = std::iter::once(word)
        .chain(extensions.iter().copied())
        .flat_map(u16::to_be_bytes)
        .collect();
    check::<Mc68000>(CodeLocation::new(0x1000), &bytes, insn);
}

// Each EA has a mode, a register field, its meaning and any extension
// words. Give the two sides different extension values and index types.
fn locations(source: bool) -> Vec<(u16, u16, Ea, Vec<u16>)> {
    let (ext, index) = if source {
        (
            0xa8d6,
            IndexRegister {
                register: Register::Address(A2),
                size: IndexSize::Long,
            },
        )
    } else {
        (
            0x6037,
            IndexRegister {
                register: Register::Data(D6),
                size: IndexSize::Word,
            },
        )
    };
    let mut items = vec![
        (7, 0, Ea::AbsoluteWord(ext), vec![ext]),
        (
            7,
            1,
            Ea::AbsoluteLong(u32::from(ext) << 16 | 0x843a),
            vec![ext, 0x843a],
        ),
    ];
    if source {
        items.push((7, 2, Ea::ProgramCounterDisplacement(ext as i16), vec![ext]));
        items.push((
            7,
            3,
            Ea::ProgramCounterIndex {
                index,
                displacement: ext as i8,
            },
            vec![ext],
        ));
    }
    for (r, (a, d)) in (0..).zip(A.into_iter().zip(D)) {
        items.extend([
            (0, r, Ea::DataRegister(d), vec![]),
            (1, r, Ea::AddressRegister(a), vec![]),
            (2, r, Ea::AddressIndirect(a), vec![]),
            (3, r, Ea::AddressPostincrement(a), vec![]),
            (4, r, Ea::AddressPredecrement(a), vec![]),
            (
                5,
                r,
                Ea::AddressDisplacement {
                    register: a,
                    displacement: ext as i16,
                },
                vec![ext],
            ),
            (
                6,
                r,
                Ea::AddressIndex {
                    register: a,
                    index,
                    displacement: ext as i8,
                },
                vec![ext],
            ),
        ]);
    }
    items
}

#[test]
fn move_reverses_only_the_destination_fields() {
    let destinations = locations(false);
    for (code, size, value, tail) in [
        (1, Size::Byte, Immediate::Byte(0xa6), vec![0xa6]),
        (
            2,
            Size::Long,
            Immediate::Long(0x8765_4321),
            vec![0x8765, 0x4321],
        ),
        (3, Size::Word, Immediate::Word(0xa627), vec![0xa627]),
    ] {
        let mut sources = locations(true);
        sources.push((7, 4, Ea::Immediate(value), tail));
        for (sm, sr, source, first) in sources {
            for &(dm, dr, destination, ref last) in &destinations {
                if size == Size::Byte && (sm == 1 || dm == 1) {
                    continue;
                }
                let insn = if let Ea::AddressRegister(destination) = destination {
                    I::MoveAddress {
                        size: if code == 2 {
                            AddressSize::Long
                        } else {
                            AddressSize::Word
                        },
                        source,
                        destination,
                    }
                } else {
                    I::Move {
                        size,
                        source,
                        destination,
                    }
                };
                let word = code << 12 | dr << 9 | dm << 6 | sm << 3 | sr;
                pair(word, &[first.as_slice(), last].concat(), insn);
            }
        }
    }
}

#[test]
fn peripheral_and_multiple_direction() {
    for (s, size) in [(0, AddressSize::Word), (0x40, AddressSize::Long)] {
        for (n, address_register) in (0..).zip(A) {
            for (d, data_register) in (0..).zip(D) {
                for (op, direction) in [
                    (0x0108, Peripheral::MemoryToRegister),
                    (0x0188, Peripheral::RegisterToMemory),
                ] {
                    pair(
                        op | d << 9 | s | n,
                        &[0xfedc],
                        I::MovePeripheral {
                            size,
                            direction,
                            data_register,
                            address_register,
                            displacement: -292,
                        },
                    );
                }
            }
            // In predecrement mode bit 0 means A7. In every other
            // MOVEM mode bit 0 means D0.
            for i in 0..16 {
                let registers = RegisterMask::from_bits(1 << i);
                for (op, direction, effective_address, bit) in [
                    (
                        0x4890,
                        Multiple::RegistersToMemory,
                        Ea::AddressIndirect(address_register),
                        i,
                    ),
                    (
                        0x48a0,
                        Multiple::RegistersToMemory,
                        Ea::AddressPredecrement(address_register),
                        15 - i,
                    ),
                    (
                        0x4c90,
                        Multiple::MemoryToRegisters,
                        Ea::AddressIndirect(address_register),
                        i,
                    ),
                    (
                        0x4c98,
                        Multiple::MemoryToRegisters,
                        Ea::AddressPostincrement(address_register),
                        i,
                    ),
                ] {
                    pair(
                        op | s | n,
                        &[1 << bit],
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
fn shifts_bits_and_paired_arithmetic() {
    use ShiftOperation::*;
    for (n, destination) in (0..).zip(D) {
        let addr = A[n as usize];
        for (code, operation) in (0..).zip([Arithmetic, Logical, RotateWithExtend, Rotate]) {
            for (bit, direction) in [(0, ShiftDirection::Right), (0x0100, ShiftDirection::Left)] {
                pair(
                    0xe0d0 | code << 9 | bit | n,
                    &[],
                    I::ShiftMemory {
                        operation,
                        direction,
                        destination: Ea::AddressIndirect(addr),
                    },
                );
                for (s, size) in (0..).zip([Size::Byte, Size::Word, Size::Long]) {
                    for (q, r) in (0..).zip(D) {
                        let amount = if q == 0 { 8 } else { q as u8 };
                        for (mode, count) in [
                            (0, ShiftCount::Immediate(amount)),
                            (0x20, ShiftCount::DataRegister(r)),
                        ] {
                            let word = 0xe000 | q << 9 | bit | s << 6 | mode | code << 3 | n;
                            pair(
                                word,
                                &[],
                                I::ShiftRegister {
                                    operation,
                                    direction,
                                    size,
                                    count,
                                    destination,
                                },
                            );
                        }
                    }
                }
            }
        }
        // A dynamic BTST with immediate EA has one byte-sized extension
        // (one word on the wire). Neither form of SBCD has an extension.
        pair(
            0x013c | n << 9,
            &[0x25],
            I::Bit {
                operation: BitOperation::Test,
                bit_number: BitNumber::DataRegister(destination),
                destination: Ea::Immediate(Immediate::Byte(0x25)),
            },
        );
        for (m, src) in (0..).zip(D) {
            let fields = n << 9 | m;
            for (bit, operands) in [
                (
                    0,
                    RegisterPair::Data {
                        source: src,
                        destination,
                    },
                ),
                (
                    8,
                    RegisterPair::AddressPredecrement {
                        source: A[m as usize],
                        destination: addr,
                    },
                ),
            ] {
                pair(0x8100 | fields | bit, &[], I::SubtractDecimal { operands });
                pair(0xc100 | fields | bit, &[], I::AddDecimal { operands });
            }
            let source = Ea::DataRegister(src);
            for (bit, mul, div) in [
                (0, MultiplicationSign::Unsigned, DivisionSign::Unsigned),
                (0x100, MultiplicationSign::Signed, DivisionSign::Signed),
            ] {
                pair(
                    0xc0c0 | bit | fields,
                    &[],
                    I::Multiply {
                        sign: mul,
                        source,
                        destination,
                    },
                );
                pair(
                    0x80c0 | bit | fields,
                    &[],
                    I::Divide {
                        sign: div,
                        source,
                        destination,
                    },
                );
            }
        }
    }
}
