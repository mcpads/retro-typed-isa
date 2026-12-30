//! NEC U10082E. Addresses below are independent examples in the
//! architectural 32-bit memory space, before any board mapping.
#![cfg(feature = "v810")]
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis, RegisterProfile, RegisterValue,
    alignment::Error,
    memory::{Image, ImageError, ImagePart, Policy, Reason, Violation},
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{Always, Conditional},
};
use v810::{
    BitStringOperation as Bit, Condition, Instruction as I,
    Location::Register as Gpr,
    MemoryOperation::{self, *},
    Register as R, RegisterOperation as Op,
    SystemRegister::Chcw,
    V810, decode_halfwords,
};

fn reg(n: u8) -> R {
    R::new(n).unwrap()
}

fn memory(operation: MemoryOperation, base: u8, displacement: i16, data: u8) -> I {
    I::Memory {
        operation,
        base: reg(base),
        displacement,
        register: reg(data),
    }
}

fn encoded(first: u16, second: u16) -> I {
    decode_halfwords(first, Some(second))
        .unwrap()
        .into_instruction()
}

fn analyze(code: &[I], seed: &[(u8, u32)]) -> RegisterAnalysis<V810> {
    let mut pc = 0x1000;
    let code: Vec<_> = code
        .iter()
        .map(|&i| {
            let current = pc;
            pc += i.encoded_len() as u32;
            (current, i)
        })
        .collect();
    // Deliberately leave r0 out of the tracked set.
    let tracked = [1, 2, 3, 4, 26, 27, 28, 29, 30, 31].map(|n| Gpr(reg(n)));
    let inputs: Vec<_> = seed.iter().map(|&(n, v)| (Gpr(reg(n)), v)).collect();
    RegisterAnalysis::analyze_with_inputs(&code, 0x1000, &tracked, &inputs).unwrap()
}

fn span(first: u32, width: u32) -> ByteSpan {
    ByteSpan::new(first, width).unwrap()
}

fn accesses(
    graph: &RegisterAnalysis<V810>,
    at: usize,
) -> Vec<(AccessKind, Result<ByteSpan, Error>)> {
    graph
        .memory_operands(at)
        .unwrap()
        .iter()
        .map(|o| (o.source.kind, o.bytes))
        .collect()
}

const ALL: Policy<'static> = Policy {
    readable: &[ByteSpan::ALL],
    writable: &[ByteSpan::ALL],
    protected: &[],
};

#[test]
fn zero_has_no_caller_binding_and_discards_only_the_load_result() {
    let zero = Gpr(R::ZERO);
    let code = [
        (0, encoded(0x401f, 0)),      // MOV -1,r0
        (2, encoded(0xc000, 0xffff)), // LD.B -1[r0],r0
    ];
    for n in [0, 1] {
        assert!(matches!(
            RegisterAnalysis::<V810>::analyze_with_inputs(&code, 0, &[zero], &[(zero, n)]),
            Err(AnalysisError::Input(0))
        ));
    }
    let a = RegisterAnalysis::<V810>::analyze(&code, 0, &[zero]).unwrap();
    assert_eq!(a.entry_constant(&zero), Some(0));
    assert_eq!(a.after(1, &zero).unwrap().constant, Some(0));
    assert_eq!(accesses(&a, 1), [(Read, Ok(span(u32::MAX, 1)))]);
    assert!(a.verify_memory(&Policy::default()).is_err());
    let b = analyze(&[memory(StoreHalfword, 0, -1, 0)], &[]);
    assert_eq!(accesses(&b, 0), [(Write, Ok(span(0xffff_fffe, 2)))]);
}

#[test]
fn high_add_preserves_the_low_half_and_carries_out_of_the_word() {
    let a = analyze(
        &[
            encoded(0x403f, 0),      // MOV -1,r1
            encoded(0xbc41, 1),      // MOVHI 1,r1,r2
            encoded(0xa062, 0xffff), // MOVEA -1,r2,r3
            encoded(0x4470, 0),      // ADD -16,r3
            encoded(0xa483, 0x7fff), // ADDI 32767,r3,r4
            memory(LoadWord, 4, 3, 4),
            memory(StoreByte, 4, 0, 3),
        ],
        &[],
    );
    for (i, dest, value) in [
        (0, 1, u32::MAX),
        (1, 2, 0xffff),
        (2, 3, 0xfffe),
        (3, 3, 0xffee),
        (4, 4, 0x17fed),
    ] {
        assert_eq!(a.after(i, &Gpr(reg(dest))).unwrap().constant, Some(value));
    }
    assert_eq!(accesses(&a, 5), [(Read, Ok(span(0x17ff0, 4)))]);
    assert_eq!(accesses(&a, 6), [(Write, Err(Error::Unresolved))]);
    assert!(a.verify_memory(&ALL).is_err());
    // A symbolic entry stays distinct from an absolute address.
    let base = Gpr(reg(2));
    let out = V810::value(&encoded(0xa062, 0xffff), &0, &Gpr(reg(3)), |l| {
        assert_eq!(*l, base);
        RegisterValue::EntryOffset { base, offset: 9 }
    });
    assert_eq!(out.offset_from(&base), Some(8));
}

#[test]
fn integer_results_use_the_input_pair_and_the_primary_result_wins_at_r30() {
    for (op, x, y, primary, second) in [
        (Op::Multiply, 0xffff_fffe, 3, 0xffff_fffa, u32::MAX),
        (Op::MultiplyUnsigned, 0xffff_fffe, 3, 0xffff_fffa, 2),
        (Op::Divide, 0xffff_fff9, 3, 0xffff_fffe, u32::MAX),
        (Op::Divide, 0x8000_0000, u32::MAX, 0x8000_0000, 0),
        (Op::DivideUnsigned, 19, 7, 2, 5),
    ] {
        for dest in [1, 30] {
            let i = I::Register {
                operation: op,
                source: reg(2),
                destination: reg(dest),
            };
            let graph = analyze(&[i], &[(dest, x), (2, y)]);
            let result = |n| graph.after(0, &Gpr(reg(n))).unwrap().constant;
            assert_eq!(result(dest), Some(primary));
            assert_eq!(result(30), Some(if dest == 30 { primary } else { second }));
        }
    }
    let a = analyze(&[I::JumpAndLink(0x40)], &[]);
    assert_eq!(a.after(0, &Gpr(R::LINK)).unwrap().constant, Some(0x1004));
}

#[test]
fn masks_and_variable_shifts_produce_only_permitted_addresses() {
    let graph = analyze(
        &[
            encoded(0xb441, 0x18), // ANDI 18h,r1,r2
            memory(StoreByte, 2, 3, 0),
        ],
        &[],
    );
    assert_eq!(
        graph.values_before(1, &Gpr(reg(2))),
        Some(&[0, 8, 16, 24][..])
    );
    let writable = [3, 11, 19, 27].map(|at| span(at, 1));
    let policy = Policy {
        writable: &writable,
        ..Default::default()
    };
    graph.verify_memory(&policy).unwrap();
    assert!(matches!(
        graph.verify_memory(&Policy {
            protected: &[span(19, 1)],
            ..policy
        }),
        Err(Violation::Operand {
            reason: Reason::Protected { address: 19, .. },
            ..
        })
    ));
    for (operation, result) in [
        (Op::ShiftLeft, 2),
        (Op::ShiftRight, 0x4000_0000),
        (Op::ShiftRightArithmetic, 0xc000_0000),
    ] {
        let i = I::Register {
            operation,
            source: reg(2),
            destination: reg(1),
        };
        let a = analyze(&[i], &[(1, 0x8000_0001), (2, 33)]);
        assert_eq!(a.after(0, &Gpr(reg(1))).unwrap().constant, Some(result));
    }
}

#[test]
fn caxi_reads_then_writes_even_when_the_lock_did_not_match() {
    // U10082E p. 51. The failure path stores the word it just read.
    let a = analyze(&[memory(CompareExchange, 1, 3, 1)], &[(1, 0xffff_fffe)]);
    let bytes = span(0, 4);
    assert_eq!(accesses(&a, 0), [(Read, Ok(bytes)), (Write, Ok(bytes))]);
    assert!(
        a.memory_operands(0)
            .unwrap()
            .iter()
            .all(|op| op.source.occurrence == Always)
    );
    assert_eq!(a.after(0, &Gpr(reg(1))).unwrap().constant, None);
    assert!(matches!(
        a.verify_memory(&Policy {
            protected: &[span(3, 1)],
            ..ALL
        }),
        Err(Violation::Operand {
            kind: Write,
            operand: 1,
            reason: Reason::Protected { address: 3, .. },
            ..
        })
    ));
    assert!(matches!(
        a.verify_memory(&Policy {
            readable: &[],
            ..ALL
        }),
        Err(Violation::Operand {
            kind: Read,
            operand: 0,
            ..
        })
    ));
}

#[test]
fn setf_preserves_both_possible_stores_when_the_status_is_unknown() {
    // U10082E pp. 90–91. Bit 4 of the selector is ignored in SETF.
    let graph = analyze(
        &[
            I::SetFlag {
                condition: Condition::Always,
                destination: reg(1),
            },
            I::SetFlagWithBit4 {
                condition: Condition::Never,
                destination: reg(2),
            },
            I::SetFlagWithBit4 {
                condition: Condition::ZeroOrEqual,
                destination: reg(3),
            },
            memory(StoreByte, 3, -1, 1),
        ],
        &[],
    );
    assert_eq!(graph.after(0, &Gpr(reg(1))).unwrap().constant, Some(1));
    assert_eq!(graph.after(1, &Gpr(reg(2))).unwrap().constant, Some(0));
    assert_eq!(graph.values_before(3, &Gpr(reg(3))), Some(&[0, 1][..]));
    let policy = Policy {
        writable: &[span(0, 1), span(u32::MAX, 1)],
        ..Default::default()
    };
    graph.verify_memory(&policy).unwrap();
    for last in [0, u32::MAX] {
        assert!(
            graph
                .verify_memory(&Policy {
                    protected: &[span(last, 1)],
                    ..policy
                })
                .is_err()
        );
    }
}

#[test]
fn no_memory_grant_is_an_io_grant() {
    for (kind, ops) in [
        (Read, [InputByte, InputHalfword, InputWord]),
        (Write, [OutputByte, OutputHalfword, OutputWord]),
    ] {
        for op in ops {
            for base in [0, 1] {
                let a = analyze(&[memory(op, base, 5, 0)], &[]);
                assert_eq!(accesses(&a, 0), [(kind, Err(Error::Unsupported))]);
                assert!(a.verify_memory(&ALL).is_err());
            }
        }
    }
}

#[test]
fn instruction_placement_is_distinct_from_data_alignment() {
    // The word at address 0FFDh + 3 shares two bytes with code
    // starting at 1002h. Masking the displacement alone would miss it.
    let store = memory(StoreWord, 1, 3, 0);
    let code = [(0x1002, store)];
    let input = Gpr(reg(1));
    assert!(matches!(
        Image::<V810>::new(&code).verify(0x1002, &[input], &[(input, 0x0ffd)], &ALL),
        Err(ImageError::Write {
            part: ImagePart::Instruction(0),
            address: 0x1002,
            ..
        })
    ));
    assert!(Image::<V810>::new(&[(0x1001, I::Nop)]).prepare().is_err());
    assert!(
        Image::<V810>::new(&[(0xffff_fffe, store)])
            .prepare()
            .is_err()
    );
    Image::<V810>::new(&[(0xffff_fffe, I::Nop)])
        .prepare()
        .unwrap();
}

#[test]
fn cache_image_includes_the_last_tag_and_filters_only_proven_commands() {
    let ldsr = |source| I::LoadSystemRegister {
        source: reg(source),
        destination: Chcw,
    };
    let check = |value| analyze(&[ldsr(1)], &[(1, value)]);
    for (command, kind) in [(0x10, Write), (0x20, Read)] {
        let a = check(0xffff_ff00 | command);
        assert_eq!(
            accesses(&a, 0),
            [
                (kind, Ok(span(0xffff_ff00, 256))),
                (kind, Ok(span(0, 1280)))
            ]
        );
        assert!(
            a.memory_operands(0)
                .unwrap()
                .iter()
                .all(|op| op.source.occurrence == Conditional)
        );
        assert_eq!(
            a.verify_memory(&Policy {
                protected: &[span(0x4ff, 1)],
                ..ALL
            })
            .is_ok(),
            kind == Read
        );
    }
    let b = check(0x8010);
    assert_eq!(accesses(&b, 0), [(Write, Ok(span(0x8000, 1536)))]);
    for n in [0x30, 0x11, 0x80] {
        let a = check(n);
        assert_eq!(
            accesses(&a, 0),
            [
                (Read, Err(Error::Unsupported)),
                (Write, Err(Error::Unsupported))
            ]
        );
        assert!(a.verify_memory(&ALL).is_err());
    }
    for n in [0, 1, 2] {
        assert!(accesses(&check(n), 0).is_empty());
    }
    assert!(accesses(&analyze(&[ldsr(0)], &[]), 0).is_empty());
    assert_eq!(
        accesses(&analyze(&[ldsr(1)], &[]), 0),
        [
            (Read, Err(Error::Unresolved)),
            (Write, Err(Error::Unresolved))
        ]
    );
}

#[test]
fn bit_strings_use_separate_source_and_destination_word_boundaries() {
    // The two source bits straddle the top of memory. The two destination
    // bits both fit in 2000h..2003h despite the high bits of r26.
    let a = analyze(
        &[I::BitString(Bit::Move)],
        &[(26, 62), (27, 63), (28, 2), (29, 0x2003), (30, u32::MAX)],
    );
    assert_eq!(
        accesses(&a, 0),
        [
            (Read, Ok(span(0xffff_fffc, 4))),
            (Read, Ok(span(0, 4))),
            (Read, Ok(span(0x2000, 4))),
            (Write, Ok(span(0x2000, 4)))
        ]
    );
    assert!(
        a.memory_operands(0)
            .unwrap()
            .iter()
            .all(|op| op.source.occurrence == Conditional)
    );
    assert!(
        a.verify_memory(&Policy {
            protected: &[span(0x2003, 1)],
            ..ALL
        })
        .is_err()
    );
    let b = analyze(
        &[I::BitString(Bit::Xor)],
        &[(28, 33), (29, 0x2000), (30, 0x1000)],
    );
    assert_eq!(
        accesses(&b, 0),
        [
            (Read, Ok(span(0x1000, 8))),
            (Read, Ok(span(0x2000, 8))),
            (Write, Ok(span(0x2000, 8)))
        ]
    );
    let missing = analyze(
        &[I::BitString(Bit::And)],
        &[(27, 0), (28, 2), (29, 0x2000), (30, 0x1000)],
    );
    assert_eq!(
        accesses(&missing, 0),
        [
            (Read, Ok(span(0x1000, 4))),
            (Read, Err(Error::Unresolved)),
            (Write, Err(Error::Unresolved))
        ]
    );
    let zero = analyze(&[I::BitString(Bit::Move)], &[(28, 0)]);
    assert!(matches!(
        zero.verify_memory(&ALL),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Unsupported),
            ..
        })
    ));
}

#[test]
fn search_covers_the_possible_last_word_in_either_direction() {
    let down = analyze(
        &[I::BitString(Bit::SearchOneDown)],
        &[(27, 32), (28, 2), (30, 3)],
    );
    assert_eq!(
        accesses(&down, 0),
        [(Read, Ok(span(0, 4))), (Read, Ok(span(0xffff_fffc, 4)))]
    );
    let up = analyze(
        &[I::BitString(Bit::SearchZeroUp)],
        &[(27, 31), (28, u32::MAX), (30, 0)],
    );
    assert_eq!(accesses(&up, 0), [(Read, Ok(span(0, 0x2000_0004)))]);
    let zero = analyze(&[I::BitString(Bit::SearchZeroDown)], &[(28, 0)]);
    assert!(accesses(&zero, 0).is_empty());
}

#[test]
fn setf_and_branch_keep_the_same_condition_when_the_entry_is_unknown() {
    // SETF Z,r3 then BZ skips the store. Only the zero result of SETF
    // can feed the address on the fallthrough.
    let gpr = Gpr(reg(3));
    let base = analyze(
        &[
            encoded(0x4872, 0),
            encoded(0x8406, 0),
            memory(StoreByte, 3, 8, 1),
            I::Nop,
        ],
        &[],
    );
    let policy = Policy {
        writable: &[span(8, 1)],
        ..Default::default()
    };
    assert!(base.verify_memory(&policy).is_err());
    let g = base.guarded();
    let store = (0..4)
        .find(|&i| base.graph().input_index(i) == Some(2))
        .unwrap();
    assert_eq!(g.branch_taken(1), None);
    assert_eq!(g.values_before(1, &gpr), Some(vec![0, 1]));
    assert_eq!(g.values_before(store, &gpr), Some(vec![0]));
    g.verify_memory(&policy).unwrap();
    let mut cert = g.certificate();
    cert.check(&base, &policy).unwrap();
    cert.states[store].clear();
    assert!(cert.check(&base, &policy).is_err());
}

#[test]
fn psw_seeds_limit_entry_and_a_whole_unknown_psw_write_reopens_it() {
    use v810::{Location::Psw, PswField::Zero};
    let z = Psw(Zero);
    let code = [
        (0, I::Nop),
        (2, encoded(0x7045, 0)),
        (4, encoded(0x8406, 0)),
        (6, memory(StoreByte, 0, 8, 1)),
        (10, I::Nop),
    ];
    let seed = |n| RegisterAnalysis::<V810>::analyze_with_inputs(&code, 0, &[z], &[(z, n)]);
    assert!(matches!(seed(2), Err(AnalysisError::Input(0))));
    let base = seed(1).unwrap();
    let g = base.guarded();
    assert_eq!(g.flags_before(0), Some(0xf0f0));
    assert_eq!(g.values_before(1, &z), Some(vec![1]));
    assert_eq!(g.flags_before(2), Some(u16::MAX));
    assert_eq!(g.branch_taken(2), None);
    assert!(g.verify_memory(&Policy::default()).is_err());
    let mut cert = g.certificate();
    cert.check(&base, &ALL).unwrap();
    cert.states[0][0].values[0] = Some(vec![0]);
    assert!(cert.check(&base, &ALL).is_err());
}

#[test]
fn shift_zero_clears_carry_even_when_the_word_is_unknown() {
    use v810::ShiftOperation;
    for op in [
        I::ShiftImmediate {
            operation: ShiftOperation::RightArithmetic,
            amount: 0,
            destination: reg(1),
        },
        I::Register {
            operation: Op::ShiftLeft,
            source: reg(2),
            destination: reg(1),
        },
        I::Register {
            operation: Op::ShiftRight,
            source: R::ZERO,
            destination: reg(1),
        },
    ] {
        let base = analyze(&[op, I::Nop], &[(2, 32)]);
        assert_eq!(base.guarded().flags_before(1).unwrap() & 0xeeee, 0);
    }
    // Register low five bits select one shift. CY is the last bit out.
    let base = analyze(&[encoded(0x1022, 0), I::Nop], &[(1, 0x8000_0000), (2, 33)]);
    let g = base.guarded();
    assert_eq!(g.flags_before(1), Some(1 << 6));
    assert_eq!(g.values_before(1, &Gpr(reg(1))), Some(vec![0]));
}

#[test]
fn logical_immediate_keeps_carry_and_clears_overflow_and_high_bits() {
    // LDSR r1,PSW sets all four bits. ANDI 0xffff,r2,r3 never produces
    // a negative result and does not depend on the incoming sign.
    let code = [encoded(0x7025, 0), encoded(0xb462, 0xffff), I::Nop];
    let partial = analyze(&code, &[(1, 15)]);
    assert_eq!(partial.guarded().flags_before(2), Some((1 << 2) | (1 << 6)));
    for (x, flags) in [(0x8000_0000, 6), (u32::MAX, 2)] {
        let base = analyze(&code, &[(1, 15), (2, x)]);
        assert_eq!(base.guarded().flags_before(2), Some(1 << flags));
    }
}
