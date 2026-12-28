//! Toshiba CPU900H-42..43 and -158. Pair both LD directions, with
//! independent address bytes. Register numbers occupy different bytes.
use super::check;
use tlcs900h::{
    CurrentRegister, DestinationMemoryInstruction as D, DestinationMemoryOperation as Write,
    GeneralRegister, Instruction as I,
    MemoryAddress::{self, *},
    OperandSize::*,
    SourceMemoryInstruction as S, SourceMemoryOperation as Read, Tlcs900H,
};

fn ld(mode: u8, address: MemoryAddress, fields: &[u8], n: u8) {
    let r = CurrentRegister::new(n).unwrap();
    let mut raw = [0; 5];
    raw[1..=fields.len()].copy_from_slice(fields);
    let last = fields.len() + 1;
    for (z, size) in [(0, Byte), (0x10, Word), (0x20, Long)] {
        raw[0] = 0xc0 | z | mode;
        raw[last] = 0x20 + n;
        check::<Tlcs900H>(
            0,
            &raw[..=last],
            I::SourceMemory(Read {
                size,
                source: address,
                instruction: S::LoadToCurrent(r),
            }),
        );
        raw[0] = 0xf0 | mode;
        raw[last] = 0x40 | z | n;
        check::<Tlcs900H>(
            0,
            &raw[..=last],
            I::DestinationMemory(Write {
                destination: address,
                instruction: D::LoadFromCurrent { size, source: r },
            }),
        );
    }
}

pub(crate) fn memory(full: bool) {
    for n in 0..8 {
        if full {
            for a in 0..=0xff_ffff {
                ld(
                    2,
                    Direct24(a),
                    &[a as u8, (a >> 8) as u8, (a >> 16) as u8],
                    n,
                );
            }
        } else {
            for a in 0..=u8::MAX {
                ld(0, Direct8(a), &[a], n);
            }
            for a in 0..=u16::MAX {
                ld(1, Direct16(a), &a.to_le_bytes(), n);
            }
        }
        for code in (0u8..=0x3c).step_by(4).chain((0xd0..=0xfc).step_by(4)) {
            let base = GeneralRegister::new(code).unwrap();
            let verify = |d: i16| {
                let [lo, hi] = d.to_le_bytes();
                ld(
                    3,
                    RegisterDisplacement {
                        base,
                        displacement: d,
                    },
                    &[code + 1, lo, hi],
                    n,
                );
            };
            if full {
                for d in i16::MIN..=i16::MAX {
                    verify(d);
                }
            } else {
                for d in [i16::MIN, -1, 0, 1, i16::MAX] {
                    verify(d);
                }
            }
        }
    }
}
