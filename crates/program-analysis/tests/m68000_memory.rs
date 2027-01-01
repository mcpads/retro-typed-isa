//! M68000PRM §§2.2 and 4, MC68000UM §2. Decode placed words, including
//! register mask order, implicit reads and the A7 byte step.
use m68000::{
    AddressRegister as A, AddressRegisterLocation as Bank, AnalysisPoint, CodeLocation,
    DataRegister, Instruction as I, Location as L, Mc68000,
    PrivilegeMode::{self, *},
};
use program_analysis::{
    ByteSpan, Definition, RegisterAnalysis,
    alignment::{Error, verify_m68000},
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Conditional,
};

#[path = "m68000_memory/movem.rs"]
mod movem;
#[path = "m68000_memory/movem_masks.rs"]
mod movem_masks;

fn point(mode: PrivilegeMode) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(0x1000), mode)
}
fn reg(r: A) -> L {
    L::AddressRegister(Bank::Register(r))
}
const SSP: L = L::AddressRegister(Bank::SupervisorStackPointer);
const USP: L = L::AddressRegister(Bank::UserStackPointer);
const D0: L = L::DataRegister {
    register: DataRegister::D0,
    byte_len: 4,
};
fn span(base: u32, len: u32) -> ByteSpan {
    ByteSpan::new(base, len).unwrap()
}

#[test]
fn image_width_must_fit_one_bus_window_even_when_the_low_endpoints_are_ordered() {
    use program_analysis::memory::ImageAddress;
    // Exercise the interval API directly. No instruction has this width.
    let bank = 1 << 24;
    for (start, width, fits) in [
        (0, bank, true),
        (0, bank + 1, false),
        (bank + 2, 2 * bank + 10, false),
        (bank + 2, bank - 2, true),
        (bank - 2, 3, false),
        (0xff00_0000, bank, true),
        (0xffff_fffe, 3, false),
        (0, 0, false),
    ] {
        assert_eq!(
            CodeLocation::new(start).instruction_bytes(width),
            fits.then(|| span(start, width)),
            "{start:#x} + {width:#x}"
        );
    }
}

fn code(words: &[u16]) -> Vec<(CodeLocation, I)> {
    let bytes: Vec<u8> = words.iter().copied().flat_map(u16::to_be_bytes).collect();
    m68000::verify_placed_program(&bytes, point(Supervisor).location)
        .unwrap()
        .into_iter()
        .map(|v| (v.location, v.instruction))
        .collect()
}
fn facts(words: &[u16], mode: PrivilegeMode, input: &[(L, u32)]) -> RegisterAnalysis<Mc68000> {
    let regs: Vec<_> = input.iter().map(|&(l, _)| l).collect();
    RegisterAnalysis::analyze_with_inputs(&code(words), point(mode), &regs, input).unwrap()
}

#[test]
fn a_mirrored_movep_can_overlap_code_on_just_the_last_lane() {
    use program_analysis::memory::{Image, ImagePart, MappedError, StorageTarget, StorageWindow};

    let program = code(&[0x01c8, 0]); // MOVEP.L D0,0(A0)
    let prepared = Image::<Mc68000>::new(&program).prepare().unwrap();
    let policy = Policy {
        writable: &[span(0x0100_0000, 0x10000)],
        // In this view the byte between the first two lanes is protected.
        protected: &[span(0xffb, 1)],
        ..Policy::default()
    };
    let windows = [0x0100_0000, 0].map(|base| StorageWindow {
        logical: span(base, 0x10000),
        space: 0,
        offset: 0,
    });
    let mapped = prepared.map_storage(&windows, &policy).unwrap();
    let base = reg(A::A0);
    let verify = |a| mapped.verify(point(Supervisor), &[base], &[(base, a)]);
    verify(0x0100_0ff8).unwrap();
    assert!(matches!(
        verify(0x0100_0ffa),
        Err(MappedError::Alias {
            input: 0,
            operand: 3,
            address: 0x0100_1000,
            alias: 0x1000,
            target: StorageTarget::Image(ImagePart::Instruction(0)),
        })
    ));
    assert!(matches!(
        verify(0x0100_0ffb),
        Err(MappedError::Alias {
            operand: 0,
            address: 0x0100_0ffb,
            alias: 0xffb,
            target: StorageTarget::Protected(0),
            ..
        })
    ));
}

#[test]
fn movep_checks_only_the_selected_byte_lanes() {
    for (op, count, kind) in [
        (0x0108, 2, Read),
        (0x0148, 4, Read),
        (0x0188, 2, Write),
        (0x01c8, 4, Write),
    ] {
        // MOVEP.W/L with displacement -1(A0), starting on an odd byte.
        let a = facts(&[op, 0xffff], Supervisor, &[(reg(A::A0), 0x2002)]);
        let parts = a.memory_operands(0).unwrap();
        assert_eq!(parts.len(), count);
        let selected: Vec<_> = (0..count).map(|i| span(0x2001 + 2 * i as u32, 1)).collect();
        for (o, b) in parts.iter().zip(&selected) {
            assert_eq!(o.bytes, Ok(*b));
            assert_eq!(o.source.kind, kind);
            assert!(std::ptr::eq(o.source, parts[0].source));
        }
        let policy = Policy {
            writable: &selected,
            readable: &selected,
            protected: &[span(0x2002, 1)],
        };
        a.verify_memory(&policy).unwrap();
        if kind == Write {
            let policy = Policy {
                protected: &selected[count - 1..],
                ..policy
            };
            assert!(matches!(
                a.verify_memory(&policy),
                Err(Violation::Operand {
                    operand,
                    reason: Reason::Protected { .. },
                    ..
                }) if operand == count - 1
            ));
        }
        let ins = code(&[op, 0xffff])[0].1;
        assert_eq!(
            verify_m68000(&ins, point(Supervisor), |_| Some(0x2002)),
            Err(Error::Unsupported)
        );
    }
}

#[test]
fn movem_uses_the_entire_mask_and_the_final_postincrement_base() {
    // MOVEM.L D0-D1/A0,-(SP), MOVEM.L (SP)+,D0-D1/A0, RTS
    let a = facts(
        &[0x48e7, 0xc080, 0x4cdf, 0x0103, 0x4e75],
        Supervisor,
        &[(SSP, 0x9000), (reg(A::A0), 0x2000)],
    );
    for (i, kind) in [(0, Write), (1, Read)] {
        let ops = a.memory_operands(i).unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].source.kind, kind);
        assert_eq!(ops[0].bytes, Ok(span(0x8ff4, 12)));
    }
    assert_eq!(a.before(1, &SSP).unwrap().constant, Some(0x8ff4));
    assert_eq!(a.before(2, &reg(A::A0)).unwrap().constant, None);
    assert_eq!(a.memory_operands(2).unwrap()[0].bytes, Ok(span(0x9000, 4)));
    // MOVEM.W (A0)+,D0/A0 followed by MOVE.W (A0),D0.
    let loaded = facts(
        &[0x4c98, 0x0101, 0x3010],
        User,
        &[(reg(A::A0), 0x3000), (D0, 0x8000_ffff)],
    );
    let data = loaded.before(1, &D0).unwrap();
    assert_eq!(data.constant, None);
    assert_eq!(data.definitions, [Definition::Write(0)].into());
    assert_eq!(
        loaded.memory_operands(1).unwrap()[0].bytes,
        Ok(span(0x3004, 2))
    );
}

fn physical(i: u16) -> L {
    if i == 7 { SSP } else { reg(A::ALL[i as usize]) }
}
fn incoming(i: u16) -> u32 {
    0x2000 + 0x100 * u32::from(i)
}
fn step(i: u16, width: u32) -> u32 {
    if i == 7 { width.max(2) } else { width }
}

#[test]
fn paired_operands_apply_each_update_in_order_including_repeated_registers() {
    // CMPM, ADDX, SUBX (B/W/L) and ABCD, SBCD (B).
    for opcode in [0xb108, 0xd108, 0x9108, 0xc108, 0x8108] {
        let cmp = opcode == 0xb108;
        let sizes = if matches!(opcode, 0xc108 | 0x8108) {
            1
        } else {
            3
        };
        for size in 0..sizes {
            let width = 1 << size;
            for src in 0..8 {
                for dst in 0..8 {
                    let word = opcode | (dst << 9) | (size << 6) | src;
                    let mut seeds = vec![(physical(src), incoming(src))];
                    if src != dst {
                        seeds.push((physical(dst), incoming(dst)));
                    }
                    let a = facts(&[word], Supervisor, &seeds);
                    let actual = a.memory_operands(0).unwrap();
                    let first = if cmp {
                        incoming(src)
                    } else {
                        incoming(src) - step(src, width)
                    };
                    let dst_base = if src != dst {
                        incoming(dst)
                    } else if cmp {
                        first + step(src, width)
                    } else {
                        first
                    };
                    let second = if cmp {
                        dst_base
                    } else {
                        dst_base - step(dst, width)
                    };
                    assert_ne!(
                        actual[0].source.location, actual[1].source.location,
                        "{word:04x}"
                    );
                    assert_eq!(actual.len(), if cmp { 2 } else { 3 }, "{word:04x}");
                    assert_eq!(
                        (actual[0].source.kind, actual[0].bytes),
                        (Read, Ok(span(first, width))),
                        "{word:04x}"
                    );
                    assert_eq!(
                        (actual[1].source.kind, actual[1].bytes),
                        (Read, Ok(span(second, width))),
                        "{word:04x}"
                    );
                    if !cmp {
                        assert_eq!(
                            (actual[2].source.kind, actual[2].bytes),
                            (Write, Ok(span(second, width))),
                            "{word:04x}"
                        );
                    }
                    let after = if cmp {
                        second + step(dst, width)
                    } else {
                        second
                    };
                    assert_eq!(
                        a.after(0, &physical(dst)).unwrap().constant,
                        Some(after),
                        "{word:04x}"
                    );
                }
            }
        }
    }
}

#[test]
fn move_destination_sees_updated_base_or_index_and_rmw_steps_once() {
    let a0 = reg(A::A0);
    // MOVE.W (A0)+,(A0)+ then CLR.W (A0)+
    let a = facts(&[0x30d8, 0x4258], Supervisor, &[(a0, 0x2000)]);
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].bytes, Ok(span(0x2000, 2)));
    assert_eq!(ops[1].bytes, Ok(span(0x2002, 2)));
    let clear = a.memory_operands(1).unwrap();
    assert_eq!((clear[0].source.kind, clear[1].source.kind), (Read, Write));
    assert!(clear.iter().all(|o| o.bytes == Ok(span(0x2004, 2))));
    assert_eq!(a.after(1, &a0).unwrap().constant, Some(0x2006));
    // MOVE.W (A0)+,(0,A1,A0.W) uses updated A0.W = -2.
    let indexed = facts(
        &[0x3398, 0x8000],
        Supervisor,
        &[(a0, 0xfffc), (reg(A::A1), 0x2000)],
    );
    assert_eq!(
        indexed.memory_operands(0).unwrap()[1].bytes,
        Ok(span(0x1ffe, 2))
    );
    let missing = facts(&[0x3398, 0x8000], Supervisor, &[(a0, 0xfffc)]);
    let ops = missing.memory_operands(0).unwrap();
    assert_eq!(ops[0].bytes, Ok(span(0xfffc, 2)));
    assert_eq!(ops[1].bytes, Err(Error::Unresolved));
}

#[test]
fn normal_frames_select_the_right_bank_and_exception_frames_stay_explicit() {
    let frame = reg(A::A6);
    // LINK A6,#-8, UNLK A6, RTS
    for (mode, sp) in [(User, 0x8000), (Supervisor, 0x9000)] {
        let a = facts(
            &[0x4e56, 0xfff8, 0x4e5e, 0x4e75],
            mode,
            &[(USP, 0x8000), (SSP, 0x9000), (frame, 0)],
        );
        let active = if mode == Supervisor { SSP } else { USP };
        assert_eq!(a.before(1, &active).unwrap().constant, Some(sp - 12));
        for (i, kind, addr) in [(0, Write, sp - 4), (1, Read, sp - 4), (2, Read, sp)] {
            let o = a.memory_operands(i).unwrap()[0];
            assert_eq!((o.source.kind, o.bytes), (kind, Ok(span(addr, 4))));
        }
    }
    let unknown = facts(&[0x4e75], Unknown, &[(USP, 0x8000), (SSP, 0x9000)]);
    assert_eq!(
        unknown.memory_operands(0).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
    let trap = facts(&[0x4e76], Supervisor, &[(SSP, 0x9000)]);
    let ops = trap.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 2);
    assert!(ops.iter().all(|o| o.source.occurrence == Conditional));
    assert_eq!(ops[0].bytes, Err(Error::Unsupported));
    assert_eq!(ops[1].bytes, Ok(span(7 * 4, 4)));
    assert!(matches!(
        trap.verify_memory(&Policy {
            readable: &[ByteSpan::ALL],
            writable: &[ByteSpan::ALL],
            protected: &[]
        }),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Unsupported),
            ..
        })
    ));
}

#[test]
fn pc_extensions_alignment_and_bus_edges_apply_to_the_whole_layout() {
    let pc = facts(&[0x4cfb, 3, 0x0006], Supervisor, &[(D0, 0xfffe)]);
    assert_eq!(pc.memory_operands(0).unwrap()[0].bytes, Ok(span(0x1008, 8)));
    let resolve = |words: &[u16], n| {
        facts(words, Supervisor, &[(reg(A::A0), n)])
            .memory_operands(0)
            .unwrap()[0]
            .bytes
    };
    assert_eq!(resolve(&[0x4cd0, 3], 0x22ff_fff8), Ok(span(0x22ff_fff8, 8)));
    assert_eq!(resolve(&[0x4cd0, 3], 0x22ff_fffa), Err(Error::Overflow));
    assert_eq!(resolve(&[0x4cd0, 3], 0xffff_fffc), Err(Error::Overflow));
    assert_eq!(
        resolve(&[0x4cd0, 3], 3),
        Err(Error::Misaligned {
            address: 3,
            alignment: 2
        })
    );
    assert_eq!(resolve(&[0x01c8, 0], 0x00ff_fffb), Err(Error::Overflow));
    assert_eq!(resolve(&[0x48e0, 0xc000], 4), Err(Error::Overflow));
    assert_eq!(resolve(&[0x4cd0, 0], 0), Err(Error::Unsupported));
}
// Check conservation against the architectural facts. The independent
// MC68000 manual first-word census lives in the CPU crate. Each first word
// here uses one extension fixture, including a nonempty MOVEM mask.
#[test]
fn every_admitted_first_word_preserves_the_architectural_memory_inventory() {
    use m68000::MemoryAddress as M;
    use program_analysis::AnalysisError;
    use typed_isa_core::{FlowError, SequenceError};
    let mut total = 0;
    let mut odd_fetches = 0;
    let mut seeds: Vec<_> = (0..8).map(|i| (physical(i), incoming(i))).collect();
    seeds.push((D0, 0));
    let regs: Vec<_> = seeds.iter().map(|&(l, _)| l).collect();
    let at = point(Supervisor);
    for word in 0u16..=u16::MAX {
        let mut bytes = [0; 24];
        bytes[..2].copy_from_slice(&word.to_be_bytes());
        if word & 0xfb80 == 0x4880 && word & 0x38 != 0 {
            bytes[3] = 3;
        }
        let Ok(decoded) = m68000::decode_bytes(&bytes) else {
            continue;
        };
        let op = decoded.instruction;
        let analysis = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
            &[(at.location, op)],
            at,
            &regs,
            &seeds,
        );
        // The MC68000 address-error frame is outside this inventory.
        // A short branch to an odd address must fail before propagating
        // register values or publishing accesses on a normal path.
        if word & 0xf001 == 0x6001 {
            assert!(
                matches!(
                    analysis,
                    Err(AnalysisError::Flow(FlowError::Semantics(SequenceError::Semantics {
                        index: 0, source: m68000::SemanticError::UnalignedTarget { target },
                    }))) if target == 0x1002u32.wrapping_add_signed(word as i8 as i32)
                ),
                "{word:04x}"
            );
            odd_fetches += 1;
            continue;
        }
        let a = analysis.unwrap_or_else(|e| panic!("{word:04x} {e:?}"));
        let parts = a.memory_operands(0).unwrap();
        let mut rest = parts.as_slice();
        for source in &a.graph().facts().instructions()[0]
            .semantics
            .location_accesses
        {
            let L::Memory(m) = source.location else {
                continue;
            };
            let count = rest
                .iter()
                .take_while(|o| std::ptr::eq(o.source, source))
                .count();
            assert!(count > 0, "lost {source:?} at {word:04x}");
            let (current, remaining) = rest.split_at(count);
            rest = remaining;
            if matches!(m.address, M::StackFrame(_)) || word == 0x4e73 {
                assert_eq!(count, 1);
                assert_eq!(current[0].bytes, Err(Error::Unsupported));
                continue;
            }
            let actual: u32 = current
                .iter()
                .map(|o| {
                    let bytes = o
                        .bytes
                        .unwrap_or_else(|e| panic!("{word:04x} {op:?} {e:?}"));
                    bytes.last() - bytes.first() + 1
                })
                .sum();
            let expected = u32::from(m.element_count) * u32::from(m.element_byte_len);
            assert_eq!(actual, expected, "{word:04x}");
        }
        assert!(rest.is_empty(), "extra effect at {word:04x}");
        total += 1;
    }
    assert_eq!(odd_fetches, 16 * 128);
    assert_eq!(total + odd_fetches, 45_816);
}

// M68000PRM §4 MOVEA, Bcc and MOVEP. MOVEA leaves C unchanged.
// Each selected base gives four separate lanes, never one seven-byte write.
#[test]
fn movep_lanes_stay_together_for_each_possible_address_register() {
    // MOVEA.L #$2000,A0 / BCC.S +6 / MOVEA.L #$2020,A0 / MOVEP.L D0,0(A0)
    let body = code(&[0x207c, 0, 0x2000, 0x6406, 0x207c, 0, 0x2020, 0x01c8, 0]);
    let a0 = reg(A::A0);
    let a = RegisterAnalysis::<Mc68000>::analyze(&body, point(User), &[a0]).unwrap();
    let i = (0..body.len())
        .find(|&i| a.graph().input_index(i) == Some(3))
        .unwrap();
    let cases = a.memory_cases(i).unwrap();
    assert!(cases.strided().is_none());
    assert_eq!(cases.alternatives().len(), 2);
    let mut lanes = Vec::new();
    for (ops, base) in cases.alternatives().iter().zip([0x2000, 0x2020]) {
        assert_eq!(ops.len(), 4);
        for (op, offset) in ops.iter().zip([0, 2, 4, 6]) {
            let lane = span(base + offset, 1);
            assert_eq!(op.source.kind, Write);
            assert_eq!(op.bytes, Ok(lane));
            lanes.push(lane);
        }
    }
    for byte in 0x2000..0x2028 {
        let result = a.verify_memory(&Policy {
            writable: &lanes,
            protected: &[span(byte, 1)],
            ..Policy::default()
        });
        let expected = match byte & 31 {
            lane @ (0 | 2 | 4 | 6) => Err(Violation::Operand {
                input: 3,
                operand: (lane / 2) as usize,
                kind: Write,
                reason: Reason::Protected {
                    region: 0,
                    address: byte,
                },
            }),
            _ => Ok(()),
        };
        assert_eq!(result, expected, "{byte:#x}");
    }
}

// Source (An)+ or -(An), destination (Am), (Am)+, -(Am), (d16,Am)
// or (d8,Am,Xi). Force a transition across the word index sign bit.
// A0.W and A0.L must see the same update as the base even if both are A0.
#[test]
fn move_uses_the_updated_base_and_index_in_all_memory_destinations() {
    let mut tails = vec![
        (2, None),
        (3, None),
        (4, None),
        (5, Some(0x8000u16)),
        (5, Some(0x7fff)),
    ];
    for xi in 0..16 {
        for width in [0, 0x0800] {
            for disp in [0x80, 0x7f] {
                tails.push((6, Some(xi << 12 | width | disp)));
            }
        }
    }
    let mut count = 0;
    for mode in [User, Supervisor] {
        let addr = |r| {
            if r == 7 && mode == User {
                USP
            } else {
                physical(r)
            }
        };
        for (size, bytes) in [(1, 1u32), (2, 4), (3, 2)] {
            for src_mode in [3, 4] {
                for src in 0..8 {
                    let delta = step(src, bytes);
                    let init = if src_mode == 3 {
                        0x17fff & !(delta - 1)
                    } else {
                        0x18000
                    };
                    let first = if src_mode == 3 { init } else { init - delta };
                    let new = if src_mode == 3 { init + delta } else { first };
                    let before = |r| {
                        if src == r {
                            init
                        } else {
                            0x20000 + incoming(r)
                        }
                    };
                    let after = |r| if src == r { new } else { before(r) };
                    for dst in 0..8 {
                        for &(dest_mode, ext) in &tails {
                            let mut seeds = vec![(addr(src), init)];
                            if src != dst {
                                seeds.push((addr(dst), before(dst)));
                            }
                            let mut base = after(dst);
                            let mut end = base;
                            match (dest_mode, ext) {
                                (2, None) => {}
                                (3, None) => end += step(dst, bytes),
                                (4, None) => {
                                    base -= step(dst, bytes);
                                    end = base;
                                }
                                (5, Some(d)) => {
                                    base = base.wrapping_add_signed(i32::from(d as i16))
                                }
                                (6, Some(w)) => {
                                    let i = (w >> 12) & 7;
                                    let raw = if w & 0x8000 == 0 {
                                        let value = 0x18010 + u32::from(i) * 8;
                                        seeds.push((
                                            L::DataRegister {
                                                register: DataRegister::ALL[i as usize],
                                                byte_len: 4,
                                            },
                                            value,
                                        ));
                                        value
                                    } else {
                                        if i != src && i != dst {
                                            seeds.push((addr(i), before(i)));
                                        }
                                        after(i)
                                    };
                                    let index = if w & 0x0800 == 0 {
                                        i32::from(raw as i16)
                                    } else {
                                        raw as i32
                                    };
                                    base = base.wrapping_add_signed(index + i32::from(w as i8));
                                }
                                _ => unreachable!(),
                            }
                            let word = size << 12 | dst << 9 | dest_mode << 6 | src_mode << 3 | src;
                            let words = [word, ext.unwrap_or_default()];
                            let a = facts(&words[..1 + usize::from(ext.is_some())], mode, &seeds);
                            let ops = a.memory_operands(0).unwrap();
                            let target = if bytes > 1 && base % 2 == 1 {
                                Err(Error::Misaligned {
                                    address: base,
                                    alignment: 2,
                                })
                            } else {
                                Ok(span(base, bytes))
                            };
                            assert_eq!(ops.len(), 2);
                            assert_eq!(
                                (ops[0].source.kind, ops[0].bytes),
                                (Read, Ok(span(first, bytes)))
                            );
                            assert_eq!(
                                (ops[1].source.kind, ops[1].bytes),
                                (Write, target),
                                "{words:04x?} {mode:?}"
                            );
                            assert_eq!(a.after(0, &addr(dst)).unwrap().constant, Some(end));
                            if src != dst {
                                assert_eq!(a.after(0, &addr(src)).unwrap().constant, Some(new));
                            }
                            count += 1;
                        }
                    }
                }
            }
        }
    }
    assert_eq!(count, 2 * 3 * 2 * 8 * 8 * (5 + 16 * 2 * 2));
}

#[test]
fn repeated_predecrement_rejects_underflow_at_the_responsible_operand() {
    // MOVE.L -(A0),-(A0). The first read is safe, only the write underflows.
    let a = facts(&[0x2120], Supervisor, &[(physical(0), 4)]);
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops[0].bytes, Ok(span(0, 4)));
    assert_eq!(ops[1].bytes, Err(Error::Overflow));
}
