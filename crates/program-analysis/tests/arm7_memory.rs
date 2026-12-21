//! ARM DDI 0100I A2.8, A4, A5 and A7. Fixed words supply the
//! addressing mode, condition and transfer size independently.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, Location, ProcessorMode, Register, RegisterLocation,
    decode_arm_bytes, decode_thumb_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::{Access, Error, verify_arm_offset},
    memory::{Policy, Reason, Violation, arm7},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
};

const IRQ: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
fn reg(at: AnalysisPoint, n: u8) -> Location {
    Location::Register(at.register_location(Register::new(n).unwrap()))
}
fn span(first: u32, count: u32) -> ByteSpan {
    ByteSpan::new(first, count).unwrap()
}

#[test]
fn conditional_str_preserves_the_original_access_and_checks_the_last_byte() {
    let r1 = reg(IRQ, 1);
    let read = |r| (Location::Register(r) == r1).then_some(0x0200_0000);
    let field = span(0x0200_0004, 4);
    let expected = Access {
        kind: Write,
        bytes: field,
    };
    for (word, occurrence) in [(0xe581_0004u32, Always), (0x1581_0004, Conditional)] {
        let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
        assert_eq!(
            verify_arm_offset::<Arm7TdmiArm>(&op, IRQ, 2, read),
            if occurrence == Always {
                Ok(expected)
            } else {
                Err(Error::Unsupported)
            }
        );
        let placed = arm7::arm_operands(&op, IRQ, read).unwrap();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].source.occurrence, occurrence);
        assert_eq!(placed[0].check_alignment(2), Ok(expected));
        assert_eq!(
            placed[0].check_alignment(8),
            Err(Error::Misaligned {
                address: 0x0200_0004,
                alignment: 8
            })
        );
        let a = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
            &[(IRQ.location, op)],
            IRQ,
            &[r1],
            &[(r1, 0x0200_0000)],
        )
        .unwrap();
        let operands = a.memory_operands(0).unwrap();
        assert_eq!(operands.len(), 1);
        assert_eq!(operands[0].source, &placed[0].source);
        assert_eq!(operands[0].bytes, Ok(field));
        let mut p = Policy {
            writable: &[field],
            ..Policy::default()
        };
        a.verify_memory(&p).unwrap();
        let deny = [span(0x0200_0007, 1)];
        p.protected = &deny;
        assert_eq!(
            a.verify_memory(&p),
            Err(Violation::Operand {
                input: 0,
                operand: 0,
                kind: Write,
                reason: Reason::Protected {
                    region: 0,
                    address: 0x0200_0007
                }
            })
        );
    }
}

#[test]
fn irq_sp_and_unknown_banks_are_never_substituted_by_the_user_stack() {
    let op = decode_thumb_bytes(&0x9202u16.to_le_bytes()).unwrap();
    let at = AnalysisPoint::thumb(IRQ.location, ProcessorMode::Irq);
    let sp = reg(at, 13);
    let other = reg(AnalysisPoint::thumb(IRQ.location, ProcessorMode::User), 13);
    let run = |inputs: &[_]| {
        RegisterAnalysis::<Arm7TdmiThumb>::analyze_with_inputs(
            &[(at.location, op)],
            at,
            &[sp, other],
            inputs,
        )
        .unwrap()
    };
    let a = run(&[(other, 0x100), (sp, 0x200)]);
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops[0].source.occurrence, Always);
    assert_eq!(ops[0].source.kind, Write);
    assert_eq!(ops[0].bytes, Ok(span(0x208, 4)));
    let b = run(&[(other, 0x100)]);
    let all = Policy {
        writable: &[ByteSpan::ALL],
        ..Policy::default()
    };
    assert!(matches!(
        b.verify_memory(&all),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Unresolved),
            ..
        })
    ));
    let unknown = AnalysisPoint::thumb(IRQ.location, ProcessorMode::Unknown);
    let result = arm7::thumb_operands(&op, unknown, |_| panic!("unknown bank queried")).unwrap();
    assert_eq!(result[0].transfer, Err(Error::Unresolved));
    assert_eq!(
        arm7::thumb_operands(&op, IRQ, |_| Some(1)),
        Err(Error::Instruction)
    );
}
fn arm(word: u32, inputs: &[(u8, u32)]) -> RegisterAnalysis<Arm7TdmiArm> {
    let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
    let inputs: Vec<_> = inputs.iter().map(|&(r, n)| (reg(IRQ, r), n)).collect();
    let locations = inputs.iter().map(|(r, _)| *r).collect::<Vec<_>>();
    RegisterAnalysis::analyze_with_inputs(&[(IRQ.location, op)], IRQ, &locations, &inputs).unwrap()
}

#[test]
fn low_word_bits_select_a_load_rotation_and_never_shift_the_storage_range() {
    for lane in 0..4 {
        for (word, kind) in [(0x1591_0000, Read), (0x1581_0000, Write)] {
            let a = arm(word, &[(1, 0xffff_fffc + lane)]);
            let detail = a.arm7_memory_operands(0).unwrap();
            let transfer = detail[0].transfer.unwrap();
            assert_eq!(transfer.bytes, span(0xffff_fffc, 4));
            assert_eq!(transfer.effective_address, 0xffff_fffc + lane);
            assert_eq!(
                transfer.rotate_right_bits,
                if kind == Read { 8 * lane as u8 } else { 0 }
            );
            assert_eq!(detail[0].source.kind, kind);
            assert_eq!(detail[0].source.occurrence, Conditional);
            assert_eq!(a.memory_operands(0).unwrap()[0].bytes, Ok(transfer.bytes));
            if lane != 0 {
                assert_eq!(
                    detail[0].check_alignment(1),
                    Err(Error::Misaligned {
                        address: 0xffff_fffc + lane,
                        alignment: 4,
                    })
                );
            }
        }
        let a = arm(0x159f_0000 + lane, &[]);
        let t = a.arm7_memory_operands(0).unwrap()[0].transfer.unwrap();
        assert_eq!(t.bytes, span(IRQ.location + 8, 4));
        assert_eq!(t.effective_address, IRQ.location + 8 + lane);
        assert_eq!(t.rotate_right_bits, 8 * lane as u8);
        let load = decode_thumb_bytes(&0x6808_u16.to_le_bytes()).unwrap();
        let at = AnalysisPoint::thumb(0x102, ProcessorMode::Irq);
        let t = arm7::thumb_operands(&load, at, |_| Some(0x1000 + lane)).unwrap()[0]
            .transfer
            .unwrap();
        assert_eq!(t.bytes, span(0x1000, 4));
        assert_eq!(t.rotate_right_bits, 8 * lane as u8);
    }
    let at = AnalysisPoint::thumb(0x102, ProcessorMode::Irq);
    let literal = decode_thumb_bytes(&0x4801_u16.to_le_bytes()).unwrap();
    let t = arm7::thumb_operands(&literal, at, |_| None).unwrap()[0]
        .transfer
        .unwrap();
    assert_eq!(t.bytes, span(0x108, 4));
    assert_eq!(t.rotate_right_bits, 0);
}

#[test]
fn errors_remain_on_the_operand_even_with_unrestricted_permissions() {
    let all = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    };
    for (word, base, err) in [
        (
            0xe1d1_00b1,
            0x100,
            Error::Misaligned {
                address: 0x101,
                alignment: 2,
            },
        ),
        (
            0xe591_f000,
            0x102,
            Error::Misaligned {
                address: 0x102,
                alignment: 4,
            },
        ),
        (
            0xe881_0005,
            0x101,
            Error::Misaligned {
                address: 0x101,
                alignment: 4,
            },
        ),
        (0xe591_0004, u32::MAX - 3, Error::Overflow),
        (0xe501_0004, 3, Error::Overflow),
        (0xe791_0f82, 0, Error::Overflow),   // LSL #31 loses a bit
        (0xe791_0062, 0, Error::Unresolved), // RRX needs carry
        (0xe881_0005, u32::MAX - 3, Error::Overflow), // second word
        (0xed91_0100, 0, Error::Unsupported), // coprocessor-defined length
    ] {
        let a = arm(word, &[(1, base), (2, 2)]);
        assert_eq!(
            a.memory_operands(0).unwrap()[0].bytes,
            Err(err),
            "{word:08x}"
        );
        assert!(matches!(a.verify_memory(&all), Err(Violation::Operand {
            input: 0, operand: 0, reason: Reason::Address(e), ..
        }) if e == err));
    }
    let underflow = decode_arm_bytes(&0xe51f_000c_u32.to_le_bytes()).unwrap();
    let at = AnalysisPoint::arm(0, ProcessorMode::Irq);
    assert_eq!(
        arm7::arm_operands(&underflow, at, |_| None).unwrap()[0].transfer,
        Err(Error::Overflow)
    );
    let nop = arm(0xe1a0_0000, &[]);
    assert!(nop.memory_operands(0).unwrap().is_empty());
    assert_eq!(nop.arm7_memory_operands(1), None);
}

#[test]
fn a_predicated_swap_keeps_both_sides_and_uses_the_physical_index_bank() {
    let a = arm(0x1102_0091, &[(2, 0x102)]);
    let detail = a.arm7_memory_operands(0).unwrap();
    assert_eq!(detail.len(), 2);
    for (op, kind, rotate) in [(&detail[0], Read, 16), (&detail[1], Write, 0)] {
        assert_eq!(op.source.kind, kind);
        assert_eq!(op.source.occurrence, Conditional);
        assert_eq!(op.transfer.unwrap().bytes, span(0x100, 4));
        assert_eq!(op.transfer.unwrap().rotate_right_bits, rotate);
    }
    let p = Policy {
        readable: &[ByteSpan::ALL],
        ..Policy::default()
    };
    assert!(matches!(
        a.verify_memory(&p),
        Err(Violation::Operand {
            operand: 1,
            kind: Write,
            ..
        })
    ));
    let op = decode_arm_bytes(&0xe7db_1088_u32.to_le_bytes()).unwrap();
    let fiq = AnalysisPoint::arm(IRQ.location, ProcessorMode::Fiq);
    let inputs = |r: RegisterLocation| {
        if Location::Register(r) == reg(fiq, 11) {
            Some(0x100)
        } else if Location::Register(r) == reg(fiq, 8) {
            Some(5)
        } else {
            None
        }
    };
    assert_eq!(
        arm7::arm_operands(&op, fiq, inputs).unwrap()[0]
            .transfer
            .unwrap()
            .bytes,
        span(0x10a, 1)
    );
    assert_eq!(
        arm7::arm_operands(&op, IRQ, inputs).unwrap()[0].transfer,
        Err(Error::Unresolved)
    );
}

#[test]
fn block_addressing_and_irq_frame_use_the_full_register_list() {
    for (word, first) in [
        (0xe881_0005, 0x100), // IA
        (0xe981_0005, 0x104), // IB
        (0xe801_0005, 0xfc),  // DA
        (0xe901_0005, 0xf8),  // DB
    ] {
        assert_eq!(
            arm(word, &[(1, 0x100)]).memory_operands(0).unwrap()[0].bytes,
            Ok(span(first, 8))
        );
    }
    let sp = reg(IRQ, 13);
    let run = |push: u32| {
        let ops = [push, 0xe58d_0000, 0xe8bd_500f, 0xe58d_0004];
        let code = std::array::from_fn::<_, 4, _>(|i| {
            (
                IRQ.location + 4 * i as u32,
                decode_arm_bytes(&ops[i].to_le_bytes()).unwrap(),
            )
        });
        RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(&code, IRQ, &[sp], &[(sp, 0x1100)])
            .unwrap()
    };
    let p = run(0xe92d_500f); // STMDB sp!,{r0-r3,r12,lr}
    let frame = span(0x10e8, 24);
    let layout = Policy {
        readable: &[frame],
        writable: &[frame, span(0x1104, 4)],
        protected: &[],
    };
    p.verify_memory(&layout).unwrap();
    assert_eq!(p.memory_operands(0).unwrap()[0].bytes, Ok(frame));
    assert_eq!(p.memory_operands(2).unwrap()[0].bytes, Ok(frame));
    assert_eq!(p.after(2, &sp).unwrap().constant, Some(0x1100));
    let conditional = run(0x192d_500f);
    assert_eq!(conditional.memory_operands(0).unwrap()[0].bytes, Ok(frame));
    assert_eq!(
        conditional.memory_operands(1).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}

#[test]
fn post_index_uses_the_old_base_and_pre_index_uses_the_updated_one() {
    for (word, addr) in [
        (0xe481_0004, 0x100),
        (0xe5a1_0004, 0x104),
        (0xe0c1_00b4, 0x100),
        (0xe1e1_00b4, 0x104),
    ] {
        let a = arm(word, &[(1, 0x100)]);
        let t = a.arm7_memory_operands(0).unwrap()[0].transfer.unwrap();
        assert_eq!(t.effective_address, addr, "{word:08x}");
        assert_eq!(
            a.after(0, &reg(IRQ, 1)).unwrap().constant,
            Some(0x104),
            "{word:08x}"
        );
    }
    let a = arm(0xe681_0002, &[(1, 0x100)]); // STR r0,[r1],r2
    assert_eq!(a.memory_operands(0).unwrap()[0].bytes, Ok(span(0x100, 4)));
    assert_eq!(a.after(0, &reg(IRQ, 1)).unwrap().constant, None);
    for (offset, first) in [(0x0a2, 4), (0x022, 0), (0x0c2, 4), (0x0e2, 4)] {
        // LSR #1, LSR #32, ASR #1 and ROR #1 on r2 = 8.
        let a = arm(0xe791_0000 | offset, &[(1, 0x100), (2, 8)]);
        assert_eq!(
            a.memory_operands(0).unwrap()[0].bytes,
            Ok(span(0x100 + first, 4))
        );
    }
}
#[test]
fn thumb_stack_and_multiple_transfers_keep_their_original_index_and_width() {
    let at = AnalysisPoint::thumb(IRQ.location, ProcessorMode::Irq);
    let sp = reg(at, 13);
    let base = reg(at, 1);
    let words = [
        0xb503u16, // PUSH {r0,r1,lr}
        0x9801,    // LDR r0,[sp,#4]
        0xbc0c,    // POP {r2,r3}
        0xc10c,    // STMIA r1!,{r2,r3}
        0xc90c,    // LDMIA r1!,{r2,r3}
        0xc902,    // LDMIA r1!,{r1} supplies an unknown r1
        0x6008,    // STR r0,[r1]
    ];
    let code: Vec<_> = words
        .into_iter()
        .enumerate()
        .map(|(i, word)| {
            (
                at.location + 2 * i as u32,
                decode_thumb_bytes(&word.to_le_bytes()).unwrap(),
            )
        })
        .collect();
    let a = RegisterAnalysis::<Arm7TdmiThumb>::analyze_with_inputs(
        &code,
        at,
        &[sp, base],
        &[(sp, 0x200), (base, 0x300)],
    )
    .unwrap();
    for (i, (kind, start, len)) in [
        (Write, 0x1f4, 12),
        (Read, 0x1f8, 4),
        (Read, 0x1f4, 8),
        (Write, 0x300, 8),
        (Read, 0x308, 8),
        (Read, 0x310, 4),
    ]
    .into_iter()
    .enumerate()
    {
        let ops = a.memory_operands(i).unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].source.kind, kind);
        assert_eq!(ops[0].bytes, Ok(span(start, len)));
        let detailed = a.arm7_memory_operands(i).unwrap();
        assert_eq!(
            detailed[0].check_alignment(4).unwrap().bytes,
            span(start, len)
        );
    }
    assert_eq!(a.after(2, &sp).unwrap().constant, Some(0x1fc));
    assert_eq!(
        a.memory_operands(6).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}

#[test]
fn a_conditional_load_keeps_both_address_origins_after_its_access() {
    let base = reg(IRQ, 1);
    let code = [
        (
            IRQ.location,
            decode_arm_bytes(&0x1591_1000u32.to_le_bytes()).unwrap(),
        ),
        (
            IRQ.location + 4,
            decode_arm_bytes(&0xe581_0004u32.to_le_bytes()).unwrap(),
        ),
    ];
    let a =
        RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(&code, IRQ, &[base], &[(base, 0x100)])
            .unwrap();
    let first = a.memory_operands(0).unwrap();
    assert_eq!(first[0].source.occurrence, Conditional);
    assert_eq!(first[0].source.kind, Read);
    assert_eq!(first[0].bytes, Ok(span(0x100, 4)));
    assert_eq!(a.before(1, &base).unwrap().definitions.len(), 2);
    assert_eq!(
        a.memory_operands(1).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}

#[test]
fn irq_stack_and_literal_base_can_be_established_in_the_same_graph() {
    use program_analysis::AnalysisError;
    type Arm = RegisterAnalysis<Arm7TdmiArm>;
    let pc = IRQ.location;
    let pool = pc + 0x20;
    let literals = [(pool, 0x0200_0000u32.to_le_bytes())];
    let r1 = reg(IRQ, 1);
    let sp = reg(IRQ, 13);
    let tracked = [r1, sp];
    let inputs = [(sp, 0x0300_7000)];
    let code = [
        (pc, 0xe59f_1018u32),  // LDR r1,[pc,#24]
        (pc + 4, 0x1581_0004), // STRNE r0,[r1,#4]
        (pc + 8, 0xe58d_0000), // STR r0,[sp]
    ]
    .map(|(at, bits)| (at, decode_arm_bytes(&bits.to_le_bytes()).unwrap()));
    let analyze = |inputs: &[(Location, u32)], literals: &[(u32, [u8; 4])]| {
        Arm::analyze_with_inputs_and_literals(&code, IRQ, &tracked, inputs, literals)
    };
    let a = analyze(&inputs, &literals).unwrap();
    let policy = Policy {
        readable: &[span(pool, 4)],
        writable: &[span(0x0200_0004, 4), span(0x0300_7000, 4)],
        protected: &[],
    };
    a.verify_memory(&policy).unwrap();
    let store = a.memory_operands(1).unwrap()[0];
    assert_eq!(store.source.occurrence, Conditional);
    assert_eq!(store.bytes, Ok(span(0x0200_0004, 4)));
    assert_eq!(
        a.memory_operands(2).unwrap()[0].bytes,
        Ok(span(0x0300_7000, 4))
    );
    for (partial, i) in [
        (
            Arm::analyze_with_literals(&code, IRQ, &tracked, &literals).unwrap(),
            2,
        ),
        (
            Arm::analyze_with_inputs(&code, IRQ, &tracked, &inputs).unwrap(),
            1,
        ),
    ] {
        assert_eq!(
            partial.memory_operands(i).unwrap()[0].bytes,
            Err(Error::Unresolved)
        );
    }
    assert!(matches!(
        analyze(&[inputs[0], inputs[0]], &literals),
        Err(AnalysisError::Input(1))
    ));
    assert!(matches!(
        analyze(&inputs, &[(pc, [0; 4])]),
        Err(AnalysisError::Literal(a)) if a == pc
    ));
    assert!(matches!(
        analyze(&inputs, &[literals[0], literals[0]]),
        Err(AnalysisError::Literal(a)) if a == pool
    ));
}
