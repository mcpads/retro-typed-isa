//! Byte oracle for masked indices, branch joins and delay slots.
//! MIPS32 Vol II ANDI, SLL, ADDU, BEQL and SW. ARM DDI 0100I A5.2.
//! SH-1/SH-2 and SH-4 Software Manuals AND, SHLL2, SHLL and MOV.L.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G, VfpuPrefixState,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::AccessKind::Write;

fn span(start: u32, width: u32) -> ByteSpan {
    ByteSpan::new(start, width).unwrap()
}

const ENTRY: AnalysisPoint = AnalysisPoint::new(0x1000, VfpuPrefixState::inactive());
fn code(words: &[u32]) -> Vec<(u32, allegrex::Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(j, &word)| {
            let pc = 0x1000 + 4 * j as u32;
            (pc, allegrex::decode_word(word, pc).unwrap())
        })
        .collect()
}

fn check(mut check: impl FnMut(&Policy<'_>) -> Result<(), Violation>, site: usize) {
    // Four fields in eight-byte records. Write only the first four bytes.
    let fields = [0x2000, 0x2008, 0x2010, 0x2018].map(|b| span(b, 4));
    for blocked in 0x1fff..=0x2020 {
        let p = Policy {
            writable: &fields,
            protected: &[span(blocked, 1)],
            ..Policy::default()
        };
        let hit = (0x2000..0x2020).contains(&blocked) && blocked % 8 < 4;
        let expect = if hit {
            Err(Violation::Operand {
                input: site,
                operand: 0,
                kind: Write,
                reason: Reason::Protected {
                    region: 0,
                    address: blocked,
                },
            })
        } else {
            Ok(())
        };
        assert_eq!(check(&p), expect, "byte {blocked:#x}");
    }
}

#[test]
fn unknown_index_has_a_provable_stride_on_both_mips_profiles() {
    // ANDI t0,a0,3 / SLL t0,t0,3 / ADDU t0,t0,a1 / SW zero,0(t0)
    let words = [0x3088_0003, 0x0008_40c0, 0x0105_4021, 0xad00_0000];
    let psp = RegisterAnalysis::<Allegrex>::analyze_with_inputs(
        &code(&words),
        ENTRY,
        &[G(R::A0), G(R::A1), G(R::T0)],
        &[(G(R::A1), 0x2000)],
    )
    .unwrap();
    // The single-address API must not return a containing interval as the access.
    assert_eq!(
        psp.memory_operands(3).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
    check(|p| psp.verify_memory(p), 3);
    use psx_r3000a::{Location::Gpr, PsxR3000A, Register as P};
    let ps = words
        .iter()
        .enumerate()
        .map(|(n, &word)| {
            let pc = 0x1000 + 4 * n as u32;
            (pc, psx_r3000a::decode_word(word, pc).unwrap())
        })
        .collect::<Vec<_>>();
    let f = RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(
        &ps,
        0x1000,
        &[Gpr(P::A0), Gpr(P::A1), Gpr(P::T0)],
        &[(Gpr(P::A1), 0x2000)],
    )
    .unwrap();
    check(|p| f.verify_memory(p), 3);
}

#[test]
fn arm_scaled_index_keeps_the_original_predicate_and_checks_each_word() {
    // AND r2,r2,#3 / STRNE r0,[r1,r2,LSL #3]
    let at = arm7tdmi::AnalysisPoint::arm(0x1000, arm7tdmi::ProcessorMode::Irq);
    let r =
        |n| arm7tdmi::Location::Register(at.register_location(arm7tdmi::Register::new(n).unwrap()));
    macro_rules! verify {
        ($cpu:ty, $decode:path) => {{
            let ops = [(0x1000, 0xe202_2003u32), (0x1004, 0x1781_0182)]
                .map(|(pc, word)| (pc, $decode(&word.to_le_bytes()).unwrap()));
            let a = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                &ops,
                at,
                &[r(1), r(2)],
                &[(r(1), 0x2000)],
            )
            .unwrap();
            check(|p| a.verify_memory(p), 1);
        }};
    }
    verify!(arm7tdmi::Arm7TdmiArm, arm7tdmi::decode_arm_bytes);
    verify!(arm946e_s::Arm946EsArm, arm946e_s::decode_arm_bytes);
}

#[test]
fn superh_index_uses_the_physical_r0_and_base() {
    // AND #3,R0 / SHLL2 R0 / SHLL R0 / MOV.L R2,@(R0,R1)
    let words = [
        (0x1000, 0xc903),
        (0x1002, 0x4008),
        (0x1004, 0x4000),
        (0x1006, 0x0126),
    ];
    use sh2::{Location::Register as Reg, Register as SR};
    let ops = words.map(|(pc, w)| (pc, sh2::decode_word(w).unwrap()));
    let f = RegisterAnalysis::<sh2::Sh2>::analyze_with_inputs(
        &ops,
        0x1000,
        &[Reg(SR::R0), Reg(SR::R1)],
        &[(Reg(SR::R1), 0x2000)],
    )
    .unwrap();
    check(|p| f.verify_memory(p), 3);
    use sh4::{FloatBank, GeneralRegisterBank as Bank, Sh4Pr0Sz0 as Cpu};
    for bank in [Bank::Primary, Bank::Banked] {
        let at = sh4::AnalysisPoint::for_profile::<Cpu>(0x1000, bank, FloatBank::Primary);
        let ops = words.map(|(pc, w)| (pc, sh4::decode_word(w, at.fpscr.unwrap()).unwrap()));
        let r = |n| sh4::Location::General(at.general_register(sh4::Register::new(n).unwrap()));
        let f = RegisterAnalysis::<Cpu>::analyze_with_inputs(
            &ops,
            at,
            &[r(0), r(1)],
            &[(r(1), 0x2000)],
        )
        .unwrap();
        check(|p| f.verify_memory(p), 3);
    }
}

#[test]
fn taken_only_slot_and_bypass_contribute_separate_destinations() {
    // ORI t0,zero,0x2000 / BEQL a0,zero,+1 / ORI t0,zero,0x2010 / SW zero,0(t0)
    let body = code(&[0x3408_2000, 0x5080_0001, 0x3408_2010, 0xad00_0000]);
    let a = RegisterAnalysis::<Allegrex>::analyze(&body, ENTRY, &[G(R::T0)]).unwrap();
    let p = Policy {
        writable: &[span(0x2000, 4), span(0x2010, 4)],
        ..Policy::default()
    };
    a.verify_memory(&p).unwrap();
    for addr in [0x2000, 0x2003, 0x2010, 0x2013] {
        assert_eq!(
            a.verify_memory(&Policy {
                protected: &[span(addr, 1)],
                ..p
            }),
            Err(Violation::Operand {
                input: 3,
                operand: 0,
                kind: Write,
                reason: Reason::Protected {
                    region: 0,
                    address: addr
                },
            })
        );
    }
}

#[test]
fn irregular_sets_and_bad_candidates_cannot_be_hidden_in_an_envelope() {
    // Two independent BEQLs, each with its own slot, join at the same store.
    // The middle candidate cannot be discarded even with identical destinations.
    let analyze = |last: u32| {
        let body = code(&[
            0x3408_2000,
            0x5080_0001,
            0x3408_2010,
            0x50a0_0001,
            0x3408_0000 | last,
            0xad00_0000,
        ]);
        RegisterAnalysis::<Allegrex>::analyze(&body, ENTRY, &[G(R::T0)]).unwrap()
    };
    let a = analyze(0x2030);
    let values = &[0x2000, 0x2010, 0x2030];
    assert_eq!(a.values_before(5, &G(R::T0)), Some(values.as_slice()));
    assert_eq!(a.before(5, &G(R::T0)).unwrap().constant, None);
    let cases = a.memory_cases(5).unwrap();
    assert_eq!(cases.alternatives().len(), 3);
    assert!(cases.strided().is_none());
    let p = Policy {
        writable: &values.map(|n| span(n, 4)),
        ..Policy::default()
    };
    a.verify_memory(&p).unwrap();
    let deny = [span(0x2013, 1)];
    assert!(matches!(
        a.verify_memory(&Policy {
            protected: &deny,
            ..p
        }),
        Err(Violation::Operand {
            reason: Reason::Protected {
                address: 0x2013,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        analyze(0x2031).verify_memory(&p),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Misaligned {
                address: 0x2031,
                ..
            }),
            ..
        })
    ));
    assert!(a.memory_cases(6).is_none());
}

#[test]
fn bounded_inputs_share_repeated_reads_and_never_truncate_a_product_or_cycle() {
    // ANDI t0,a0,255 / ADDU t0,t0,t0 / ADDU t0,t0,t0 / SW zero,0(t0)
    let r = G(R::T0);
    let f = RegisterAnalysis::<Allegrex>::analyze(
        &code(&[0x3088_00ff, 0x0108_4021, 0x0108_4021, 0xad00_0000]),
        ENTRY,
        &[r],
    )
    .unwrap();
    let numbers = (0..=255).map(|x| 4 * x).collect::<Vec<_>>();
    assert_eq!(f.values_after(2, &r), Some(numbers.as_slice()));
    let series = f.memory_cases(3).unwrap().strided().unwrap();
    for (i, &n) in numbers.iter().enumerate() {
        assert_eq!(series.element(i as u32), Some(span(n, 4)));
    }
    let p = Policy {
        writable: &[span(0, 1024)],
        ..Policy::default()
    };
    f.verify_memory(&p).unwrap();
    let unknown = |words: &[u32]| {
        let g = RegisterAnalysis::<Allegrex>::analyze(&code(words), ENTRY, &[r, G(R::T1)]).unwrap();
        assert!(g.values_before(words.len() - 1, &r).is_none());
        assert!(matches!(
            g.verify_memory(&p),
            Err(Violation::Operand {
                reason: Reason::Address(Error::Unresolved),
                ..
            })
        ));
    };
    // Independent 32 x 16 inputs exceed the expression budget.
    unknown(&[0x3088_001f, 0x30a9_000f, 0x0109_4021, 0xad00_0000]);
    // Both arms must be known. A write from a0 can destroy the known value.
    unknown(&[0x3408_0000, 0x50a0_0001, 0x0080_4021, 0xad00_0000]);
    // An unbounded sequence of +4 updates on a backedge is not a finite table.
    unknown(&[
        0x3408_0000,
        0x2484_0000,
        0x1480_fffe,
        0x2508_0004,
        0xad00_0000,
    ]);
}

#[test]
fn address_choices_obey_mapping_gaps_and_aliases_byte_for_byte() {
    use program_analysis::memory::{Image, MappedError, StorageWindow};
    let body = code(&[0x3408_2000, 0x5080_0001, 0x3408_2010, 0xad00_0000]);
    let image = Image::<Allegrex>::new(&body).prepare().unwrap();
    let p = Policy {
        writable: &[span(0x2000, 20)],
        ..Policy::default()
    };
    let check = |offset| {
        let mut windows = vec![
            StorageWindow {
                logical: span(0x1000, 16),
                space: 1,
                offset: 0,
            },
            StorageWindow {
                logical: span(0x2000, 4),
                space: 1,
                offset: 64,
            },
            StorageWindow {
                logical: span(0x2010, 3),
                space: 1,
                offset: 80,
            },
        ];
        if let Some(offset) = offset {
            windows.push(StorageWindow {
                logical: span(0x2013, 1),
                space: 1,
                offset,
            });
        }
        image
            .map_storage(&windows, &p)
            .unwrap()
            .verify(ENTRY, &[G(R::T0)], &[])
            .map(|_| ())
    };
    check(Some(83)).unwrap();
    assert!(matches!(
        check(None),
        Err(MappedError::Unmapped {
            input: 3,
            address: 0x2013,
            ..
        })
    ));
    assert!(matches!(
        check(Some(15)),
        Err(MappedError::Alias {
            input: 3,
            address: 0x2013,
            alias: 0x100f,
            ..
        })
    ));
}

#[test]
fn thumb_low_register_index_has_the_same_four_fields() {
    // ARM DDI 0100I, Thumb MOV r3,#3 / AND r2,r3 / LSL r2,r2,#3 / STR r0,[r1,r2].
    let at = arm7tdmi::AnalysisPoint::thumb(0x1000, arm7tdmi::ProcessorMode::Irq);
    let r =
        |n| arm7tdmi::Location::Register(at.register_location(arm7tdmi::Register::new(n).unwrap()));
    macro_rules! verify {
        ($cpu:ty, $decode:path) => {{
            let ops = [
                (0x1000, 0x2303u16),
                (0x1002, 0x401a),
                (0x1004, 0x00d2),
                (0x1006, 0x5088),
            ]
            .map(|(pc, word)| (pc, $decode(&word.to_le_bytes()).unwrap()));
            let a = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                &ops,
                at,
                &[r(1), r(2), r(3)],
                &[(r(1), 0x2000)],
            )
            .unwrap();
            check(|p| a.verify_memory(p), 3);
        }};
    }
    verify!(arm7tdmi::Arm7TdmiThumb, arm7tdmi::decode_thumb_bytes);
    verify!(arm946e_s::Arm946EsThumb, arm946e_s::decode_thumb_bytes);
}

#[test]
fn byte_register_join_recombines_h_and_l_for_both_profiles() {
    // LD HL,$20F0 / JR NZ,+2 / LD L,$FC / LD (HL),A.
    let bytes: [(u16, &[u8]); 4] = [
        (0x4000, &[0x21, 0xf0, 0x20]),
        (0x4003, &[0x20, 2]),
        (0x4005, &[0x2e, 0xfc]),
        (0x4007, &[0x77]),
    ];
    macro_rules! verify {
        ($c:ident, $cpu:ty, $loc:ident) => {{
            use $c::{ByteRegister::*, Location::$loc as Reg};
            let code = bytes.map(|(pc, b)| (pc, $c::decode_bytes(b).unwrap().into_instruction()));
            let a = RegisterAnalysis::<$cpu>::analyze(&code, 0x4000, &[Reg(H), Reg(L)]).unwrap();
            let allowed = [span(0x20f0, 1), span(0x20fc, 1)];
            for blocked in 0x20ef..=0x20fd {
                let result = a.verify_memory(&Policy {
                    writable: &allowed,
                    protected: &[span(blocked, 1)],
                    ..Policy::default()
                });
                assert_eq!(
                    result.is_err(),
                    matches!(blocked, 0x20f0 | 0x20fc),
                    "{blocked:#x} {result:?}"
                );
            }
        }};
    }
    verify!(sm83, sm83::Sm83, Register);
    verify!(z80, z80::Z80, ByteRegister);
}
