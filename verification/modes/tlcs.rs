//! Toshiba CPU900H-9, 42–46, 91 and 164. Count only complete views
//! inside one register. The fourth byte in each DMA count/mode row is
//! crossed out in §3.2.5. DMAM is a single byte (TMP95C061B-19).
use super::{check, reject, unencodable};
use tlcs900h::{
    AnalysisPoint, CurrentRegister, GeneralRegister, Instruction as I, Location,
    OperandSize::{self, Byte, Long, Word},
    RegisterEncoding::{self, Current, Extended},
    RegisterInstruction as R, RegisterOperation, Tlcs900H,
};
use typed_isa_core::{AccessKind, StaticSemantics, TypedIsa};

const WIDTHS: [(u8, OperandSize, u8); 3] = [(0xc8, Byte, 1), (0xd8, Word, 2), (0xe8, Long, 4)];

fn reg(i: u8) -> CurrentRegister {
    CurrentRegister::new(i).unwrap()
}

fn general(code: u8, width: u8) -> bool {
    (matches!(code>>4,0..=3|13..=15)) && code % width == 0
}

fn register(size: OperandSize, r: RegisterEncoding, instruction: R) -> I {
    I::Register(RegisterOperation {
        size,
        register: r,
        instruction,
    })
}

use crate::tlcs_families::ldc as map;
use map::control;

#[test]
pub(crate) fn control_register_access_width_and_direction() {
    let mut both = 0;
    let mut first = None;
    let mut valid = 0;
    for (primary, size, width) in WIDTHS {
        for n in 0..264u16 {
            let code = n as u8;
            let compact = n >= 256;
            let r = if compact {
                Some(Current(reg(code)))
            } else if general(code, 1) {
                Some(Extended(GeneralRegister::new(code).unwrap()))
            } else {
                None
            };
            let prefix = if compact {
                vec![primary + code]
            } else {
                vec![primary - 1, code]
            };
            for control_code in 0..=255u8 {
                for (op, instruction, access) in [
                    (0x2e, R::LoadControl { control_code }, AccessKind::Write),
                    (0x2f, R::StoreControl { control_code }, AccessKind::Read),
                ] {
                    let mut raw = prefix.clone();
                    raw.extend([op, control_code]);
                    let Some(r) = r else {
                        reject::<Tlcs900H>(0, &raw);
                        continue;
                    };
                    let i = register(size, r, instruction);
                    if (compact || general(code, width)) && control(size, control_code) {
                        check::<Tlcs900H>(0, &raw, i);
                        let facts = Tlcs900H::semantics(&i, &AnalysisPoint::new(0)).unwrap();
                        let expected = match size {
                            Byte => Location::ControlRegister(control_code),
                            Word => Location::ControlRegisterWord(control_code),
                            Long => Location::ControlRegisterLong(control_code),
                        };
                        assert!(
                            facts
                                .location_accesses
                                .iter()
                                .any(|a| a.location == expected && a.kind == access)
                        );
                        valid += 1;
                    } else {
                        let d = Tlcs900H::decode_one(&raw, &0);
                        let e = Tlcs900H::encode_one(&i, &0);
                        if d.as_ref().is_ok_and(|v| v.instruction() == &i)
                            && e.as_ref().is_ok_and(|v| v.as_slice() == raw)
                        {
                            both += 1;
                            first.get_or_insert(raw);
                        } else {
                            assert!(d.is_err() && e.is_err(), "{raw:02x?} {i:?}");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(valid, 2 * (120 * 46 + 64 * 21 + 36 * 8));
    assert_eq!(
        both, 0,
        "forbidden encodings accepted in both directions, first {first:02x?}"
    );
}

#[test]
fn all_direct8_and_direct16_loads() {
    super::tlcs_addresses::memory(false);
    let i = I::SourceMemory(tlcs900h::SourceMemoryOperation {
        size: Long,
        source: tlcs900h::MemoryAddress::Direct24(0x0100_0000),
        instruction: tlcs900h::SourceMemoryInstruction::LoadToCurrent(reg(7)),
    });
    unencodable::<Tlcs900H>(0, i);
}

// CPU900H-43 and -45. Enumerate reserved, unmapped and unaligned
// extension fields as well as every named byte and word index.
#[test]
fn extension_fields() {
    use tlcs900h::MemoryAddress::*;
    use tlcs900h::{
        DestinationMemoryInstruction as Store, DestinationMemoryOperation as Write,
        SourceMemoryInstruction as Load, SourceMemoryOperation as Read, Step::*,
    };
    let mapped = |n| general(n, 1).then(|| GeneralRegister::new(n).unwrap());
    let verify = |mode, tail: &[u8], expected, valid| {
        for (z, size, _) in WIDTHS {
            for store in [false, true] {
                let mut bytes = vec![if store { 0xf0 + mode } else { z - 8 + mode }];
                bytes.extend_from_slice(tail);
                let other = reg(7);
                bytes.push(if store { 0x47 + (z - 0xc8) } else { 0x27 });
                let instruction = |address| {
                    if store {
                        I::DestinationMemory(Write {
                            destination: address,
                            instruction: Store::LoadFromCurrent {
                                size,
                                source: other,
                            },
                        })
                    } else {
                        I::SourceMemory(Read {
                            size,
                            source: address,
                            instruction: Load::LoadToCurrent(other),
                        })
                    }
                };
                if valid {
                    check::<Tlcs900H>(0, &bytes, instruction(Option::unwrap(expected)));
                } else {
                    reject::<Tlcs900H>(0, &bytes);
                    if let Some(a) = expected {
                        unencodable::<Tlcs900H>(0, instruction(a));
                    }
                }
            }
        }
    };
    for e in 0u8..=255 {
        let base = mapped(e & 0xfc);
        match e & 3 {
            0 => verify(3, &[e], base.map(Register), base.is_some()),
            1 => verify(
                3,
                &[e, 0, 0x80],
                base.map(|base| RegisterDisplacement {
                    base,
                    displacement: i16::MIN,
                }),
                base.is_some(),
            ),
            _ if matches!(e, 3 | 7) => (),
            _ => verify(3, &[e, 0, 0], None, false),
        }
        let step = [Some(One), Some(Two), Some(Four), None][usize::from(e & 3)];
        for mode in [4, 5] {
            let ea = base.zip(step).map(|(register, step)| {
                if mode == 4 {
                    PreDecrement { register, step }
                } else {
                    PostIncrement { register, step }
                }
            });
            verify(mode, &[e], ea, ea.is_some());
        }
        for i in 0u8..=255 {
            for (tag, width) in [(3, 1), (7, 2)] {
                let expected = mapped(e).zip(mapped(i)).map(|(base, index)| {
                    if width == 1 {
                        IndexedByte { base, index }
                    } else {
                        IndexedWord { base, index }
                    }
                });
                verify(
                    3,
                    &[tag, e, i],
                    expected,
                    general(e, 4) && general(i, width),
                );
            }
        }
    }
}

// CPU900H-161: the operand encoded in MINC/MDEC is modulus minus
// stride, not the modulus.  The allowed powers start at 2 * stride.
#[test]
fn modulo_immediates() {
    use tlcs900h::Step::*;
    for (selector, step, shift) in [(0, One, 0), (1, Two, 1), (2, Four, 2)] {
        for subtract in [false, true] {
            let opcode = if subtract { 0x3c } else { 0x38 } + selector;
            let instruction = |modulus| {
                register(
                    Word,
                    Current(reg(6)),
                    if subtract {
                        R::ModuloDecrement { step, modulus }
                    } else {
                        R::ModuloIncrement { step, modulus }
                    },
                )
            };
            for value in 0..=u16::MAX {
                let [lo, hi] = value.to_le_bytes();
                let bytes = [0xde, opcode, lo, hi];
                let stride = 1u32 << shift;
                let m = u32::from(value) + stride;
                let allowed = |n| ((shift + 1)..=15).any(|k| 1u32 << k == n);
                if allowed(m) {
                    check::<Tlcs900H>(0, &bytes, instruction(m as u16));
                } else {
                    reject::<Tlcs900H>(0, &bytes);
                }
                if !allowed(u32::from(value)) {
                    unencodable::<Tlcs900H>(0, instruction(value));
                }
            }
        }
    }
}

// CPU900H-74, -109..110. In MUL/DIV RR,r the prefix selects the
// narrow r and the opcode selects RR. For rr,# the prefix itself
// selects the double-width result. MULA always has a long accumulator.
#[test]
fn paired_multiply_and_divide_registers() {
    for (primary, size, width) in WIDTHS {
        for n in 0..264u16 {
            let code = n as u8;
            let compact = n >= 256;
            let prefix = if compact {
                vec![primary + code]
            } else {
                vec![primary - 1, code]
            };
            let r = if compact {
                Some(Current(reg(code)))
            } else if general(code, 1) {
                Some(Extended(GeneralRegister::new(code).unwrap()))
            } else {
                None
            };
            let verify = |tail: &[u8], op, allowed| {
                let raw = [prefix.as_slice(), tail].concat();
                if allowed {
                    check::<Tlcs900H>(0, &raw, register(size, r.unwrap(), op));
                } else {
                    reject::<Tlcs900H>(0, &raw);
                    if let Some(r) = r {
                        unencodable::<Tlcs900H>(0, register(size, r, op));
                    }
                }
            };
            verify(
                &[0x19],
                R::MultiplyAccumulate,
                size == Word && (compact || general(code, 4)),
            );
            for (base, immediate, signed, divide) in [
                (0x40, 8, false, false),
                (0x48, 9, true, false),
                (0x50, 10, false, true),
                (0x58, 11, true, true),
            ] {
                for j in 0..8 {
                    let source = reg(j);
                    let op = if divide {
                        R::DivideCurrent { source, signed }
                    } else {
                        R::MultiplyCurrent { source, signed }
                    };
                    let pair = size == Word || (size == Byte && matches!(j, 1 | 3 | 5 | 7));
                    verify(&[base + j], op, pair && (compact || general(code, width)));
                }
                let pair = if compact {
                    size == Word || (size == Byte && matches!(code, 1 | 3 | 5 | 7))
                } else {
                    size != Long && general(code, 2 * width)
                };
                let value = match size {
                    Byte => 0x91,
                    Word => 0x8a91,
                    Long => 0xa1b2_8a91,
                };
                let op = if divide {
                    R::DivideImmediate { signed, value }
                } else {
                    R::MultiplyImmediate { signed, value }
                };
                let encoded = [immediate, 0x91, 0x8a, 0xb2, 0xa1];
                verify(&encoded[..=width as usize], op, pair);
            }
        }
    }
}
