//! ARM DDI 0100I, A2.4 (the PC), A4 (instruction descriptions) and
//! A5 (addressing modes 1 and 2). Decode fixed ARM words independently
//! of the register transfer rules under test.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, ArmInstruction, Flag, Location, ProcessorMode, Register,
    decode_arm_bytes,
};
#[cfg(feature = "arm946e-s")]
use arm946e_s::{Arm946EsArm, ArmInstruction as V5};
use program_analysis::{Definition, RegisterAnalysis, verify_value_paths};
use std::collections::BTreeSet;
use typed_isa_core::PathAction;

type Arm = RegisterAnalysis<Arm7TdmiArm>;

fn point(mode: ProcessorMode) -> AnalysisPoint {
    AnalysisPoint::arm(0x100, mode)
}
fn loc(n: u8, mode: ProcessorMode) -> Location {
    Location::Register(point(mode).register_location(Register::new(n).unwrap()))
}
fn r(n: u8) -> Location {
    loc(n, ProcessorMode::Unknown)
}
fn code(words: &[u32]) -> Vec<(u32, ArmInstruction)> {
    words
        .iter()
        .enumerate()
        .map(|(idx, word)| {
            (
                0x100 + idx as u32 * 4,
                decode_arm_bytes(&word.to_le_bytes()).unwrap(),
            )
        })
        .collect()
}

#[test]
fn rotated_immediates_shifted_add_and_subtract_keep_exact_values_in_both_profiles() {
    let program = code(&[
        0xe3a0_2cab, // MOV r2, #0xab00
        0xe382_201c, // ORR r2, r2, #0x1c
        0xe082_4102, // ADD r4, r2, r2, LSL #2
        0xe244_501c, // SUB r5, r4, #0x1c
    ]);
    let regs = [r(2), r(4), r(5)];
    let entry = point(ProcessorMode::Unknown);
    let base = Arm::analyze(&program, entry, &regs).unwrap();
    #[cfg(feature = "arm946e-s")]
    let extended: Vec<_> = program.iter().map(|&(at, i)| (at, V5::Armv4T(i))).collect();
    #[cfg(feature = "arm946e-s")]
    let v5 = RegisterAnalysis::<Arm946EsArm>::analyze(&extended, entry, &regs).unwrap();
    for (idx, (reg, expected)) in [
        (2, 0xab00),
        (2, 0xab1c),
        (4, 5 * 0xab1c),
        (5, 5 * 0xab1c - 0x1c),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(base.after(idx, &r(reg)).unwrap().constant, Some(expected));
        #[cfg(feature = "arm946e-s")]
        assert_eq!(base.after(idx, &r(reg)), v5.after(idx, &r(reg)));
    }
    let partial = Arm::analyze(&program, entry, &[r(4), r(5)]).unwrap();
    assert_eq!(partial.after(3, &r(5)).unwrap().constant, None);
}

#[test]
fn conditional_writers_keep_both_origins_and_extensions_cannot_reuse_a_stale_value() {
    let entry = point(ProcessorMode::Unknown);
    let program = code(&[0xe3a0_2cab, 0x1382_2020]); // MOV then ORRNE
    let f = Arm::analyze(&program, entry, &[r(2)]).unwrap();
    let value = f.after(1, &r(2)).unwrap();
    assert_eq!(value.constant, None);
    assert_eq!(
        value.definitions,
        BTreeSet::from([Definition::Write(0), Definition::Write(1)])
    );
    #[cfg(feature = "arm946e-s")]
    {
        let r2 = Register::new(2).unwrap();
        let v5 = RegisterAnalysis::<Arm946EsArm>::analyze(
            &[
                (0x100, V5::Armv4T(program[0].1)),
                (
                    0x104,
                    V5::CountLeadingZeros {
                        condition: arm7tdmi::Condition::Always,
                        destination: r2,
                        source: r2,
                    },
                ),
            ],
            entry,
            &[r(2)],
        )
        .unwrap();
        assert_eq!(v5.before(1, &r(2)).unwrap().constant, Some(0xab00));
        assert_eq!(v5.after(1, &r(2)).unwrap().constant, None);
    }
}

#[test]
fn carry_unknown_shift_counts_and_pc_operands_do_not_supply_immediate_values() {
    for word in [0xe1a0_3062, 0xe1a0_3412, 0xe2a2_3001, 0xe1a0_300f] {
        // RRX, LSL by unknown r4, ADC, MOV from PC
        let f = Arm::analyze(
            &code(&[0xe3a0_2001, 0xe3a0_3001, word]),
            point(ProcessorMode::Unknown),
            &[r(2), r(3)],
        )
        .unwrap();
        assert_eq!(f.before(2, &r(3)).unwrap().constant, Some(1));
        assert_eq!(f.after(2, &r(3)).unwrap().constant, None);
    }
}

#[test]
fn literal_uses_arm_pc_bias_sign_and_width_and_rejects_a_false_predicate_assumption() {
    let pool = [
        (0x120, [0xef, 0xbe, 0xad, 0xde]),
        (0xf0, [1, 2, 3, 4]),
        (0x11c, [0; 4]),
    ];
    for (word, expected) in [
        (0xe59f_1018, Some(0xdead_beef)), // LDR r1, [pc, #24]
        (0xe51f_1018, Some(0x0403_0201)), // LDR r1, [pc, #-24]
        (0x159f_1018, None),              // LDRNE
        (0xe5df_1018, None),              // LDRB
        (0xe590_1018, None),              // base r0
        (0xe59f_1019, Some(0xefde_adbe)), // ROR 8
        (0xe59f_101a, Some(0xbeef_dead)), // ROR 16
        (0xe59f_101b, Some(0xadbe_efde)), // ROR 24
        (0xe51f_1017, Some(0x0104_0302)), // subtract to byte 1 of 0xf0
        (0x159f_1019, None),              // conditional unaligned LDR
        (0xe59f_1020, None),              // absent
    ] {
        let program = code(&[word]);
        let entry = point(ProcessorMode::Unknown);
        let base = Arm::analyze_with_literals(&program, entry, &[r(1)], &pool).unwrap();
        assert_eq!(
            base.after(0, &r(1)).unwrap().constant,
            expected,
            "{word:#x}"
        );
        #[cfg(feature = "arm946e-s")]
        {
            let v5 = RegisterAnalysis::<Arm946EsArm>::analyze_with_literals(
                &[(0x100, V5::Armv4T(program[0].1))],
                entry,
                &[r(1)],
                &pool,
            )
            .unwrap();
            assert_eq!(base.after(0, &r(1)), v5.after(0, &r(1)));
        }
    }
}

#[test]
fn unaligned_pointer_uses_one_pool_word_and_rotates_before_consumption() {
    let pc = 0x0800_0408;
    let op = decode_arm_bytes(&0xe59f_0031_u32.to_le_bytes()).unwrap();
    let entry = AnalysisPoint::arm(pc, ProcessorMode::System);
    let pool = [(0x0800_0440, 0x0400_0202_u32.to_le_bytes())];
    let f = Arm::analyze_with_literals(&[(pc, op)], entry, &[r(0)], &pool).unwrap();
    assert_eq!(f.after(0, &r(0)).unwrap().constant, Some(0x0204_0002));
    let missing = Arm::analyze_with_literals(&[(pc, op)], entry, &[r(0)], &[]).unwrap();
    assert_eq!(missing.after(0, &r(0)).unwrap().constant, None);
}

#[test]
fn resolved_and_unknown_banks_have_distinct_reaching_definitions() {
    use ProcessorMode::{Fiq, System, Unknown};
    let regs = [loc(8, System), loc(8, Fiq)];
    let program = code(&[0xe3a0_8007]); // MOV r8, #7
    assert!(Arm::analyze(&program, point(Unknown), &[r(8)]).is_err());
    for mode in [System, Fiq, Unknown] {
        let f = Arm::analyze(&program, point(mode), &regs).unwrap();
        for reg in &regs {
            let value = f.after(0, reg).unwrap();
            let exact = *reg == loc(8, mode);
            assert_eq!(value.constant, exact.then_some(7));
            assert_eq!(value.definitions.contains(&Definition::Entry), !exact);
            assert_eq!(
                value.definitions.contains(&Definition::Write(0)),
                exact || mode == Unknown
            );
        }
    }
}

#[test]
fn equal_immediates_can_have_different_flag_effects() {
    let entry = point(ProcessorMode::System);
    let zero = Location::Flag(Flag::Zero);
    // The S bit changes the status effects, even when r4 is identical.
    for (word, writes_flags) in [(0xe3a0_40a5, false), (0xe3b0_40a5, true)] {
        let p = code(&[word]); // MOV or MOVS r4, #0xa5
        let base = Arm::analyze(&p, entry, &[r(4)]).unwrap();
        assert_eq!(base.after(0, &r(4)).unwrap().constant, Some(0xa5));
        let v4 = &base.graph().facts().instructions()[0].semantics;
        assert_eq!(v4.may_write::<Arm7TdmiArm>(&zero), writes_flags);
        #[cfg(feature = "arm946e-s")]
        {
            let extended = RegisterAnalysis::<Arm946EsArm>::analyze(
                &[(p[0].0, V5::Armv4T(p[0].1))],
                entry,
                &[r(4)],
            )
            .unwrap();
            assert_eq!(extended.after(0, &r(4)), base.after(0, &r(4)));
            let v5 = &extended.graph().facts().instructions()[0].semantics;
            assert_eq!(v5.may_write::<Arm946EsArm>(&zero), writes_flags);
        }
    }
}

#[test]
fn msr_register_preserves_arm_state_without_assuming_a_new_bank() {
    // DDI 0100I A4.1.39. MSR cannot change T in a defined execution.
    // The ISA facts for the register form do not use propagated constants.
    // MOV r2, #0xd3 / MSR CPSR_c, r2 / MOV sp, r2
    let p = code(&[0xe3a0_20d3, 0xe121_f002, 0xe1a0_d002]);
    let entry = point(ProcessorMode::System);
    let next = AnalysisPoint::arm(0x108, ProcessorMode::Unknown);
    let a = Arm::analyze(&p[..2], entry, &[r(2)]).unwrap();
    assert_eq!(a.before(1, &r(2)).unwrap().constant, Some(0xd3));
    assert_eq!(a.graph().external_successors(1).unwrap(), [next]);
    let banks = [
        loc(13, ProcessorMode::System),
        loc(13, ProcessorMode::Supervisor),
    ];
    let full = Arm::analyze(&p, entry, &banks).unwrap();
    assert_eq!(full.graph().facts().instructions()[2].point, next);
    for reg in &banks {
        let defs = &full.after(2, reg).unwrap().definitions;
        assert!(defs.contains(&Definition::Entry) && defs.contains(&Definition::Write(2)));
    }
    #[cfg(feature = "arm946e-s")]
    {
        let v5: Vec<_> = p.iter().map(|&(pc, i)| (pc, V5::Armv4T(i))).collect();
        let b = RegisterAnalysis::<Arm946EsArm>::analyze(&v5[..2], entry, &[r(2)]).unwrap();
        assert_eq!(b.before(1, &r(2)), a.before(1, &r(2)));
        assert_eq!(b.graph().external_successors(1).unwrap(), [next]);
        let extended = RegisterAnalysis::<Arm946EsArm>::analyze(&v5, entry, &banks).unwrap();
        assert_eq!(extended.graph().facts().instructions()[2].point, next);
        for reg in &banks {
            assert_eq!(extended.after(2, reg), full.after(2, reg));
        }
    }
}

#[test]
fn stack_adjustment_and_copy_are_relative_to_the_selected_entry_stack() {
    let sp = loc(13, ProcessorMode::System);
    let program = code(&[0xe24d_d020, 0xe1a0_400d, 0xe284_4010, 0xe12f_ff1e]); // SUB, MOV, ADD, BX lr
    verify_value_paths::<Arm7TdmiArm, _, _>(
        &program,
        point(ProcessorMode::System),
        &[sp, r(4)],
        (),
        |step, _, before, _| {
            if step.index == 3 {
                assert_eq!(before.get(&sp).offset_from(&sp), Some(-32));
                assert_eq!(before.get(&r(4)).offset_from(&sp), Some(-16));
                Ok::<_, &str>(PathAction::Exit)
            } else {
                Ok(PathAction::Continue)
            }
        },
    )
    .unwrap();
}

// ARM DDI 0100I A5.1.5–A5.1.13 and the Thumb register shift group.
// A register supplies only bits 7:0. Immediate 0 and register 0
// have distinct meanings for both right shifts and ROR.
#[test]
fn shifts_use_the_low_byte_of_the_count_and_distinguish_32_from_zero() {
    use arm7tdmi::Arm7TdmiThumb;
    let x = 0x8000_0001;
    let all = u32::MAX;
    let expected = [
        (0, [x, x, x, x]),
        (1, [2, 0x4000_0000, 0xc000_0000, 0xc000_0000]),
        (31, [0x8000_0000, 1, all, 3]),
        (32, [0, 0, all, x]),
        (33, [0, 0, all, 0xc000_0000]),
        (255, [0, 0, all, 3]),
        (256, [x, x, x, x]),
    ];
    for (count, results) in expected {
        for (kind, want) in results.into_iter().enumerate() {
            let arm = 0xe1a0_2110 | ((kind as u32) << 5); // MOV r2,r0,shift r1
            let thumb = 0x4008u16 | ([2, 3, 4, 7][kind] << 6); // shift r0,r1
            let inputs = [(r(0), x), (r(1), count)];
            let registers = [r(0), r(1), r(2)];
            macro_rules! check {
                ($module:ident, $a:ty, $t:ty) => {{
                    let f = RegisterAnalysis::<$a>::analyze_with_inputs(
                        &[(
                            0x100,
                            $module::decode_arm_bytes(&arm.to_le_bytes()).unwrap(),
                        )],
                        point(ProcessorMode::Irq),
                        &registers,
                        &inputs,
                    )
                    .unwrap();
                    assert_eq!(
                        f.after(0, &r(2)).unwrap().constant,
                        Some(want),
                        "{arm:x} count {count}"
                    );
                    let f = RegisterAnalysis::<$t>::analyze_with_inputs(
                        &[(
                            0x100,
                            $module::decode_thumb_bytes(&thumb.to_le_bytes()).unwrap(),
                        )],
                        AnalysisPoint::thumb(0x100, ProcessorMode::Irq),
                        &registers,
                        &inputs,
                    )
                    .unwrap();
                    assert_eq!(
                        f.after(0, &r(0)).unwrap().constant,
                        Some(want),
                        "{thumb:x} count {count}"
                    );
                }};
            }
            check!(arm7tdmi, Arm7TdmiArm, Arm7TdmiThumb);
            #[cfg(feature = "arm946e-s")]
            check!(arm946e_s, Arm946EsArm, arm946e_s::Arm946EsThumb);
        }
    }
}

#[test]
fn immediate_zero_selects_lsr_32_asr_32_or_carry_dependent_rrx() {
    for (word, want) in [
        (0xe1a0_2020, Some(0)),
        (0xe1a0_2040, Some(u32::MAX)),
        (0xe1a0_2060, None),
        (0xe1a0_20e0, Some(0xc000_0000)), // ROR #1
    ] {
        let f = Arm::analyze_with_inputs(
            &code(&[word]),
            point(ProcessorMode::User),
            &[r(0), r(2)],
            &[(r(0), 0x8000_0001)],
        )
        .unwrap();
        assert_eq!(f.after(0, &r(2)).unwrap().constant, want, "{word:x}");
    }
}
