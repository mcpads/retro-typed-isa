use super::*;
use tlcs900h::{
    DestinationMemoryInstruction as D, DestinationMemoryOperation as Write,
    MemoryAddress::{self, *},
    SourceMemoryInstruction as M, SourceMemoryOperation as Read, Step,
};

// The instruction list on p. 165 separates RLD (06) and RRD (07).
// Appendix C, p. 170 duplicates RLD in the second column.
fn source(address: MemoryAddress, size: OperandSize, op: u8) -> Option<(M, usize, bool)> {
    let low = op & 7;
    let r = reg(low);
    let bw = size != Long;
    let current = matches!(address, CurrentIndirect(_));
    let pair = size == Word || (size == Byte && matches!(low, 1 | 3 | 5 | 7));
    Some(match op {
        0x04 => (M::Push, 0, bw),
        0x06 => (M::RotateLeftDigit, 0, size == Byte),
        0x07 => (M::RotateRightDigit, 0, size == Byte),
        0x10..=0x13 => {
            let block = [
                M::LoadIncrement,
                M::LoadIncrementRepeat,
                M::LoadDecrement,
                M::LoadDecrementRepeat,
            ];
            (
                block[low as usize],
                0,
                bw && (address == CurrentIndirect(reg(3)) || address == CurrentIndirect(reg(5))),
            )
        }
        0x14..=0x17 => {
            let block = [
                M::CompareIncrement,
                M::CompareIncrementRepeat,
                M::CompareDecrement,
                M::CompareDecrementRepeat,
            ];
            (block[low as usize - 4], 0, bw && current)
        }
        0x19 => (M::LoadToDirect16(0xd391), 2, bw),
        0x20..=0x27 => (M::LoadToCurrent(r), 0, true),
        0x30..=0x37 => (M::ExchangeCurrent(r), 0, bw),
        0x38..=0x3f => {
            let (value, len) = if size == Byte { (0x91, 1) } else { (0xd391, 2) };
            (
                M::ArithmeticImmediate {
                    operation: ALU[low as usize],
                    value,
                },
                len,
                bw,
            )
        }
        0x40..=0x4f => (
            M::MultiplyCurrent {
                signed: op >= 0x48,
                destination: r,
            },
            0,
            pair,
        ),
        0x50..=0x5f => (
            M::DivideCurrent {
                signed: op >= 0x58,
                destination: r,
            },
            0,
            pair,
        ),
        0x60..=0x67 => (M::Increment(count(low)), 0, bw),
        0x68..=0x6f => (M::Decrement(count(low)), 0, bw),
        0x78..=0x7f => (M::Shift(SHIFT[low as usize]), 0, bw),
        0x80..=0xff => (
            M::ArithmeticCurrent {
                operation: ALU[(op as usize - 0x80) / 16],
                current: r,
                destination_is_memory: op & 8 != 0,
            },
            0,
            true,
        ),
        _ => return None,
    })
}

fn destination(address: MemoryAddress, op: u8) -> Option<(D, usize, bool)> {
    let low = op & 7;
    let r = reg(low);
    let cond = CC[usize::from(op & 15)];
    let (instruction, tail) = match op {
        0 => (D::LoadImmediateByte(0x91), 1),
        2 => (D::LoadImmediateWord(0xd391), 2),
        4 => (D::PopByte, 0),
        6 => (D::PopWord, 0),
        0x14 => (D::LoadFromDirect16Byte(0xd391), 2),
        0x16 => (D::LoadFromDirect16Word(0xd391), 2),
        0x20..=0x27 => (D::LoadAddressWord(r), 0),
        0x28..=0x2c => (D::CarryAccumulator(BITS[low as usize]), 0),
        0x30..=0x37 => (D::LoadAddressLong(r), 0),
        0x40..=0x47 | 0x50..=0x57 | 0x60..=0x67 => {
            let size = [Byte, Word, Long][op as usize / 16 - 4];
            (D::LoadFromCurrent { size, source: r }, 0)
        }
        0x80..=0xcf => (
            D::BitImmediate {
                operation: BITS[(op as usize - 0x80) / 8],
                bit: low,
            },
            0,
        ),
        0xd0..=0xdf => (D::Jump(cond), 0),
        0xe0..=0xef => (D::Call(cond), 0),
        0xf0..=0xff => (D::Return(cond), 0),
        _ => return None,
    };
    let valid = match instruction {
        D::Return(_) => address == CurrentIndirect(reg(0)),
        D::LoadAddressWord(_) | D::LoadAddressLong(_) => true,
        _ => !matches!(address, PcRelative(_)),
    };
    Some((instruction, tail, valid))
}

fn row(mode: u8, fields: &[u8], address: Option<MemoryAddress>) -> usize {
    let mut raw = [0xa5; 10];
    let n = fields.len() + 1;
    raw[1..n].copy_from_slice(fields);
    raw[n + 1..n + 3].copy_from_slice(&[0x91, 0xd3]);
    let mut total = 0;
    for (prefix, size) in [
        (0x80, Some(Byte)),
        (0x90, Some(Word)),
        (0xa0, Some(Long)),
        (0xb0, None),
    ] {
        raw[0] = prefix + mode;
        for op in 0..=u8::MAX {
            raw[n] = op;
            let expected = address.and_then(|a| {
                if let Some(size) = size {
                    let (instruction, tail, valid) = source(a, size, op)?;
                    Some((
                        I::SourceMemory(Read {
                            size,
                            source: a,
                            instruction,
                        }),
                        n + 1 + tail,
                        valid && !matches!(a, PcRelative(_)),
                    ))
                } else {
                    let (instruction, tail, valid) = destination(a, op)?;
                    Some((
                        I::DestinationMemory(Write {
                            destination: a,
                            instruction,
                        }),
                        n + 1 + tail,
                        valid,
                    ))
                }
            });
            total += usize::from(verify(&raw, expected));
        }
    }
    total
}

// Source bytes, words and longwords have 196, 210, 136 general
// selectors. Destination has 163. Add the dedicated block and RET
// encodings only on their fixed first bytes. LDAR is a separate row.
fn address_row(mode: u8, fields: &[u8], address: Option<MemoryAddress>) {
    let general = 196 + 210 + 136 + 163;
    let expected = match address {
        None => 0,
        Some(PcRelative(_)) => 16,
        Some(CurrentIndirect(r)) => {
            general
                + 8
                + match r.index() {
                    0 => 16,
                    3 | 5 => 8,
                    _ => 0,
                }
        }
        Some(_) => general,
    };
    assert_eq!(
        row(mode, fields, address),
        expected,
        "{mode:02x} {fields:02x?}"
    );
}

pub(crate) fn addresses(full: bool) {
    for r in 0..8 {
        let base = reg(r);
        address_row(r, &[], Some(CurrentIndirect(base)));
        for displacement in i8::MIN..=i8::MAX {
            address_row(
                r + 8,
                &[displacement as u8],
                Some(CurrentDisplacement { base, displacement }),
            );
        }
    }
    for a in 0..=u8::MAX {
        address_row(0x40, &[a], Some(Direct8(a)));
    }
    for a in [
        0u32, 1, 0xffff, 0x10000, 0x5713ab, 0x7fffff, 0x800000, 0xffffff,
    ] {
        address_row(0x42, &a.to_le_bytes()[..3], Some(Direct24(a)));
    }
    let words = |f: &dyn Fn(u16)| {
        if full {
            (0..=u16::MAX).for_each(f);
        } else {
            [0, 1, 0x1234, 0x7fff, 0x8000, 0xffff]
                .into_iter()
                .for_each(f);
        }
    };
    words(&|a| {
        address_row(0x41, &a.to_le_bytes(), Some(Direct16(a)));
        let [l, h] = a.to_le_bytes();
        address_row(0x43, &[0x13, l, h], Some(PcRelative(a as i16)));
    });
    for e in 0u8..=255 {
        let register = general(e & 0xfc, 4);
        let step = [Some(Step::One), Some(Step::Two), Some(Step::Four), None][e as usize % 4];
        address_row(
            0x44,
            &[e],
            register
                .zip(step)
                .map(|(register, step)| PreDecrement { register, step }),
        );
        address_row(
            0x45,
            &[e],
            register
                .zip(step)
                .map(|(register, step)| PostIncrement { register, step }),
        );
        match e {
            3 | 7 => {
                for b in 0..=255u8 {
                    for j in 0..=255u8 {
                        if !full && !matches!(b, 0 | 1 | 0x3c | 0x40 | 0xd0 | 0xe0 | 0xfc | 0xff) {
                            continue;
                        }
                        let a = general(b, 4)
                            .zip(general(j, if e == 3 { 1 } else { 2 }))
                            .map(|(base, index)| {
                                if e == 3 {
                                    IndexedByte { base, index }
                                } else {
                                    IndexedWord { base, index }
                                }
                            });
                        address_row(0x43, &[e, b, j], a);
                    }
                }
            }
            0x13 => (), // LDAR above
            _ if e % 4 == 0 => address_row(0x43, &[e], register.map(Register)),
            _ if e % 4 == 1 && register.is_some() => words(&|d| {
                let [lo, hi] = d.to_le_bytes();
                address_row(
                    0x43,
                    &[e, lo, hi],
                    register.map(|base| RegisterDisplacement {
                        base,
                        displacement: d as i16,
                    }),
                );
            }),
            _ => address_row(0x43, &[e, 0x34, 0x81], None),
        }
    }
    for primary in [0xc6, 0xd6, 0xe6, 0xf6] {
        for next in 0..=255 {
            let mut bytes = [0; 10];
            bytes[..2].copy_from_slice(&[primary, next]);
            reject::<Tlcs900H>(0, &bytes);
        }
    }
}
