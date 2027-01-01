//! IBM Gekko and 750CL manuals, chapters 2, 4 and 12. Raw words and
//! expected byte spans are specified here independently of the encoder.
#![cfg(feature = "powerpc-gekko-750cl")]
use powerpc_gekko_750cl::{
    AnalysisPoint, GeneralRegister, Instruction, IntegerExceptionField, Location as L,
    PowerPc750Cl, PowerPcGekko, QuantizationRegister, SpecialPurposeRegister as Spr,
    decode_750cl_word, decode_gekko_word,
};
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis, RegisterProfile, RegisterValue,
    alignment::Error,
    memory::{
        Image, MappedError, MemoryProfile, Policy, Reason, StorageError, StorageWindow, Violation,
    },
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{Always, Conditional},
};

const ENTRY: AnalysisPoint = AnalysisPoint::new(0x1000);
const XER: L = L::SpecialPurposeRegister(Spr::Xer);
const COUNT: L = L::IntegerExceptionField(IntegerExceptionField::StringByteCount);
const ALL: Policy<'static> = Policy {
    readable: &[ByteSpan::ALL],
    writable: &[ByteSpan::ALL],
    protected: &[],
};

fn r(n: u8) -> L {
    L::GeneralRegister(GeneralRegister::new(n).unwrap())
}
fn q(n: u8) -> L {
    L::QuantizationRegister(QuantizationRegister::new(n).unwrap())
}
fn span(address: u32, n: u32) -> ByteSpan {
    ByteSpan::new(address, n).unwrap()
}

fn code(words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(n, &word)| {
            let pc = ENTRY.location + 4 * n as u32;
            (pc, decode_gekko_word(word, pc).unwrap())
        })
        .collect()
}

fn analyze(words: &[u32], inputs: &[(L, u32)]) -> RegisterAnalysis<PowerPcGekko> {
    let locs = [
        r(0),
        r(1),
        r(3),
        r(4),
        r(5),
        r(6),
        r(8),
        r(31),
        XER,
        COUNT,
        q(2),
        q(7),
    ];
    RegisterAnalysis::analyze_with_inputs(&code(words), ENTRY, &locs, inputs).unwrap()
}

fn operand(
    a: &RegisterAnalysis<PowerPcGekko>,
    index: usize,
    kind: AccessKind,
) -> Result<ByteSpan, Error> {
    let operands = a.memory_operands(index).unwrap();
    assert_eq!(operands.len(), 1);
    assert_eq!(operands[0].source.kind, kind);
    operands[0].bytes
}

#[test]
fn zero_base_is_distinct_from_gpr_zero_and_address_addition_wraps() {
    // lwz r4,-4(0) / lwzx r4,0,r0 / lbz r4,5(r3) / lwz r4,-2(0)
    let words = [0x8080_fffc, 0x7c80_002e, 0x8883_0005, 0x8080_fffe];
    let a = analyze(&words, &[(r(0), 0x6001), (r(3), 0xffff_fffe)]);
    assert_eq!(operand(&a, 0, Read), Ok(span(0xffff_fffc, 4)));
    assert_eq!(operand(&a, 1, Read), Ok(span(0x6001, 4)));
    assert_eq!(operand(&a, 2, Read), Ok(span(3, 1)));
    assert_eq!(operand(&a, 3, Read), Err(Error::Overflow));
    assert!(a.memory_operands(4).is_none());
    let unknown = analyze(&words, &[]);
    assert_eq!(operand(&unknown, 0, Read), Ok(span(0xffff_fffc, 4)));
    assert_eq!(operand(&unknown, 1, Read), Err(Error::Unresolved));
    assert!(unknown.verify_memory(&ALL).is_err());
}

#[test]
fn arithmetic_and_update_use_the_old_base_and_leave_load_values_unknown() {
    let a = analyze(
        &[
            0x3c60_8000, // lis r3,0x8000
            0x6063_8000, // ori r3,r3,0x8000
            0x3863_8000, // addi r3,r3,-32768
            0x9463_fffc, // stwu r3,-4(r3)
            0x7c83_006e, // lwzux r4,r3,r0
            0x8063_0004, // lwz r3,4(r3) replaces the base with loaded data
            0x9083_0000, // stw r4,0(r3)
        ],
        &[(r(0), 8), (r(4), 9)],
    );
    assert_eq!(a.after(2, &r(3)).unwrap().constant, Some(0x8000_0000));
    assert_eq!(operand(&a, 3, Write), Ok(span(0x7fff_fffc, 4)));
    assert_eq!(a.after(3, &r(3)).unwrap().constant, Some(0x7fff_fffc));
    assert_eq!(operand(&a, 4, Read), Ok(span(0x8000_0004, 4)));
    assert_eq!(a.after(4, &r(3)).unwrap().constant, Some(0x8000_0004));
    assert_eq!(a.after(4, &r(4)).unwrap().constant, None);
    assert_eq!(operand(&a, 5, Read), Ok(span(0x8000_0008, 4)));
    assert_eq!(operand(&a, 6, Write), Err(Error::Unresolved));
    // stwux r4,r3,r3. Only one read of the old value is needed.
    let doubled = analyze(&[0x7c83_196e], &[(r(3), 0x8000_0001)]);
    assert_eq!(operand(&doubled, 0, Write), Ok(span(2, 4)));
    assert_eq!(doubled.after(0, &r(3)).unwrap().constant, Some(2));
}

#[test]
fn symbolic_stack_offsets_and_carry_producing_adds() {
    let old = RegisterValue::EntryOffset {
        base: r(1),
        offset: 4,
    };
    // stwu r1,-16(r1)
    let store = decode_gekko_word(0x9421_fff0, 0x1000).unwrap();
    let next = PowerPc750Cl::value(&store, &ENTRY, &r(1), |l| {
        if *l == r(1) {
            old
        } else {
            RegisterValue::Unknown
        }
    });
    assert_eq!(next.offset_from(&r(1)), Some(-12));
    // addi r3,0,-1 uses literal zero. addic r4,r0,-1 uses GPR0.
    let a = analyze(&[0x3860_ffff, 0x3080_ffff], &[(r(0), 10)]);
    assert_eq!(a.after(0, &r(3)).unwrap().constant, Some(u32::MAX));
    assert_eq!(a.after(1, &r(4)).unwrap().constant, Some(9));
}

#[test]
fn ordinary_floating_multiple_and_reversed_access_alignment() {
    // Width is independent of the alignment in section 4.5.6.
    for (word, kind, width) in [
        (0xc883_0000, Read, 8),    // lfd
        (0xd883_0000, Write, 8),   // stfd
        (0x7c83_07ae, Write, 4),   // stfiwx
        (0xbbc3_0000, Read, 8),    // lmw r30
        (0xbc03_0000, Write, 128), // stmw r0
        (0x7c83_0028, Read, 4),    // lwarx
        (0x7c83_012d, Write, 4),   // stwcx.
    ] {
        let check = |address| operand(&analyze(&[word], &[(r(3), address), (r(0), 0)]), 0, kind);
        assert_eq!(check(0x2004), Ok(span(0x2004, width)), "{word:08x}");
        assert_eq!(
            check(0x2002),
            Err(Error::Misaligned {
                address: 0x2002,
                alignment: 4
            })
        );
    }
    // lhbrx and stwbrx reverse data, preserving the byte addresses.
    let a = analyze(&[0x7c83_062c, 0x7c83_052c], &[(r(3), 0x2100), (r(0), 1)]);
    assert_eq!(operand(&a, 0, Read), Ok(span(0x2101, 2)));
    assert_eq!(operand(&a, 1, Write), Ok(span(0x2101, 4)));
}

#[test]
fn reservation_does_not_excuse_a_conditional_write() {
    let a = analyze(&[0x7c83_0028, 0x7c83_012d], &[(r(3), 0x2000), (r(0), 4)]);
    assert_eq!(a.memory_operands(0).unwrap()[0].source.occurrence, Always);
    assert_eq!(
        a.memory_operands(1).unwrap()[0].source.occurrence,
        Conditional
    );
    assert_eq!(operand(&a, 1, Write), Ok(span(0x2004, 4)));
    let policy = Policy {
        protected: &[span(0x2007, 1)],
        ..ALL
    };
    assert!(matches!(
        a.verify_memory(&policy),
        Err(Violation::Operand {
            input: 1,
            kind: Write,
            reason: Reason::Protected {
                address: 0x2007,
                ..
            },
            ..
        })
    ));
    assert!(matches!(
        a.verify_memory(&Policy {
            readable: &[span(0x2004, 3)],
            ..ALL
        }),
        Err(Violation::Operand {
            input: 0,
            kind: Read,
            reason: Reason::Outside { .. },
            ..
        })
    ));
}

#[test]
fn gqr_uses_the_correct_register_field_and_number_of_lanes() {
    let words = [
        0xe023_2ffc, // psq_l f1,-4(r3),0,2
        0xe023_affc, // psq_l f1,-4(r3),1,2
        0xf023_2ffc, // psq_st f1,-4(r3),0,2
        0xf023_affc, // psq_st f1,-4(r3),1,2
    ];
    // Scale fields are deliberately nonzero. LD_TYPE and ST_TYPE differ.
    for (raw, load, store) in [
        (0x3f00_3f04, 4, 1),
        (0x0104_0105, 1, 2),
        (0x0005_0006, 2, 1),
        (0x0006_0007, 1, 2),
        (0x0007_0000, 2, 4),
    ] {
        let a = analyze(&words, &[(r(3), 0x2008), (q(7), 0), (q(2), raw)]);
        assert_eq!(operand(&a, 0, Read), Ok(span(0x2004, 2 * load)));
        assert_eq!(operand(&a, 1, Read), Ok(span(0x2004, load)));
        assert_eq!(operand(&a, 2, Write), Ok(span(0x2004, 2 * store)));
        assert_eq!(operand(&a, 3, Write), Ok(span(0x2004, store)));
    }
    let a = analyze(&words, &[(r(3), 0x2005), (q(2), 0x0005_0000)]);
    assert_eq!(operand(&a, 0, Read), Ok(span(0x2001, 4)));
    assert_eq!(
        operand(&a, 3, Write),
        Err(Error::Misaligned {
            address: 0x2001,
            alignment: 4
        })
    );
    for kind in 1..=3 {
        let a = analyze(&words, &[(r(3), 0x2008), (q(2), kind)]);
        assert_eq!(operand(&a, 0, Read), Ok(span(0x2004, 8)));
        assert_eq!(operand(&a, 2, Write), Err(Error::Unsupported));
        assert!(a.verify_memory(&ALL).is_err());
    }
    let unknown = analyze(&words, &[(r(3), 0x2008), (q(7), 4)]);
    assert_eq!(operand(&unknown, 0, Read), Err(Error::Unresolved));
}

#[test]
fn writing_gqr_via_its_spr_alias_changes_both_directions() {
    let words = [
        0x7cb2_e3a6, // mtspr 914,r5
        0xe423_2fff, // psq_lu f1,-1(r3),0,2
        0x1023_054e, // psq_stux f1,r3,r0,1,2
    ];
    let a = analyze(
        &words,
        &[(q(2), 0), (r(5), 0x0004_0007), (r(3), 10), (r(0), 4)],
    );
    assert_eq!(a.after(0, &q(2)).unwrap().constant, Some(0x0004_0007));
    assert_eq!(operand(&a, 1, Read), Ok(span(9, 2)));
    assert_eq!(operand(&a, 2, Write), Ok(span(13, 2)));
    assert_eq!(a.after(2, &r(3)).unwrap().constant, Some(13));
    let unknown = analyze(&words, &[(q(2), 0), (r(3), 9)]);
    assert_eq!(operand(&unknown, 1, Read), Err(Error::Unresolved));
}

const LSWX: u32 = 0x7d03_242a; // r8,r3,r4
const STSWX: u32 = 0x7d03_252a;

#[test]
fn xer_zero_elides_only_memory_and_the_nonzero_count_is_exact() {
    for (word, kind) in [(LSWX, Read), (STSWX, Write)] {
        let zero = analyze(&[word], &[(XER, 0xe000_0000), (r(8), 42)]);
        assert!(zero.memory_operands(0).unwrap().is_empty());
        zero.verify_memory(&Policy::default()).unwrap();
        if word == LSWX {
            assert_eq!(zero.after(0, &r(8)).unwrap().constant, None);
        }
        let missing = analyze(&[word], &[(r(3), 1), (r(4), 0)]);
        assert_eq!(operand(&missing, 0, kind), Err(Error::Unresolved));
        let exact = analyze(&[word], &[(XER, 0x8000_0007), (r(3), 0x3001), (r(4), 2)]);
        assert_eq!(operand(&exact, 0, kind), Ok(span(0x3003, 7)));
        assert_eq!(
            exact.memory_operands(0).unwrap()[0].source.occurrence,
            Conditional
        );
    }
    let a = analyze(&[STSWX], &[(COUNT, 127), (r(3), 0x3000), (r(4), 0)]);
    assert_eq!(operand(&a, 0, Write), Ok(span(0x3000, 127)));
    let bad = analyze(&[STSWX], &[(COUNT, 0), (XER, 4), (r(3), 0), (r(4), 0)]);
    assert_eq!(operand(&bad, 0, Write), Err(Error::Unsupported));
    assert!(matches!(
        RegisterAnalysis::<PowerPcGekko>::analyze_with_inputs(
            &code(&[STSWX]),
            ENTRY,
            &[COUNT],
            &[(COUNT, 128)]
        ),
        Err(AnalysisError::Input(0))
    ));
}

#[test]
fn mtxer_defines_the_count_and_unrelated_flag_writes_keep_it() {
    // mtspr XER,r5 / addic r6,r0,-1 (updates CA) / stswx r8,r3,r4
    let words = [0x7ca1_03a6, 0x30c0_ffff, STSWX];
    let a = analyze(
        &words,
        &[(COUNT, 0), (r(5), 0xe000_000b), (r(3), 1), (r(4), 2)],
    );
    assert_eq!(a.after(0, &XER).unwrap().constant, Some(0xe000_000b));
    assert_eq!(a.after(1, &XER).unwrap().constant, None);
    assert_eq!(a.after(1, &COUNT).unwrap().constant, Some(11));
    assert_eq!(operand(&a, 2, Write), Ok(span(3, 11)));
    let unknown = analyze(&words, &[(COUNT, 0), (XER, 0), (r(3), 1), (r(4), 2)]);
    assert_eq!(operand(&unknown, 2, Write), Err(Error::Unresolved));
}

#[test]
fn lswx_rejects_a_destination_range_that_covers_an_address_register() {
    // lswx r31,0,r4. The fifth byte would load r0, the suppressed base.
    let check = |n| operand(&analyze(&[0x7fe0_242a], &[(COUNT, n), (r(4), 1)]), 0, Read);
    assert_eq!(check(4), Ok(span(1, 4)));
    assert_eq!(check(5), Err(Error::Unsupported));
    // lswx r3,r8,r4. The index is the second destination.
    let a = analyze(&[0x7c68_242a], &[(r(8), 7), (r(4), 3), (COUNT, 5)]);
    assert_eq!(operand(&a, 0, Read), Err(Error::Unsupported));
}

#[test]
fn immediate_string_zero_means_32_and_boundaries_depend_on_alignment() {
    // stswi r8,r3,0 stores 32 bytes. lswi r8,r3,5 reads exactly five,
    // although it also clears the low three bytes of r9.
    let check = |address| operand(&analyze(&[0x7d03_05aa], &[(r(3), address)]), 0, Write);
    assert_eq!(check(0x1fe0), Ok(span(0x1fe0, 32)));
    assert_eq!(
        check(0x1fe1),
        Err(Error::Misaligned {
            address: 0x1fe1,
            alignment: 4
        })
    );
    assert_eq!(check(0x1ffc), Ok(span(0x1ffc, 32)));
    assert_eq!(check(0x0fff_fffc), Err(Error::Unsupported));
    let a = analyze(&[0x7d03_2caa], &[(r(3), 0x1ffb)]);
    assert_eq!(operand(&a, 0, Read), Ok(span(0x1ffb, 5)));
}

#[test]
fn block_zero_covers_the_cache_line_and_other_spaces_do_not_fall_through() {
    for word in [0x7c03_07ec, 0x1003_07ec] {
        // dcbz / dcbz_l r3,r0
        let a = analyze(&[word], &[(r(3), 0xffff_fffd), (r(0), 2)]);
        let ops = a.memory_operands(0).unwrap();
        assert_eq!(ops[0].source.kind, Write);
        assert_eq!(ops[0].source.occurrence, Conditional);
        assert_eq!(ops[0].bytes, Ok(span(0xffff_ffe0, 32)));
        if word == 0x7c03_07ec {
            assert_eq!(ops.len(), 2);
            assert_eq!(ops[1].source.kind, Write);
            assert_eq!(ops[1].source.occurrence, Conditional);
            assert_eq!(ops[1].bytes, Err(Error::Unresolved));
            assert!(matches!(
                a.verify_memory(&ALL),
                Err(Violation::Operand {
                    reason: Reason::Address(Error::Unresolved),
                    ..
                })
            ));
        } else {
            assert_eq!(ops.len(), 1);
            a.verify_memory(&ALL).unwrap();
        }
        let policy = Policy {
            protected: &[span(0xffff_ffe0, 1)],
            ..ALL
        };
        assert!(a.verify_memory(&policy).is_err());
    }
    for word in [
        0x7c03_00ac, // dcbf
        0x7c03_006c, // dcbst
        0x7c03_03ac, // dcbi
        0x7c03_07ac, // icbi
        0x7c03_022c, // dcbt
        0x7c03_01ec, // dcbtst
        0x7c83_026c, // eciwx
        0x7c83_036c, // ecowx
        0x7cbb_e3a6, // mtspr DMA_L,r5
    ] {
        let a = analyze(&[word], &[(r(3), 0x4000), (r(0), 4)]);
        assert!(
            matches!(
                a.verify_memory(&ALL),
                Err(Violation::Operand {
                    reason: Reason::Address(Error::Unsupported),
                    ..
                })
            ),
            "{word:08x}"
        );
    }
    assert!(
        analyze(&[0x7c00_04ac], &[])
            .memory_operands(0)
            .unwrap()
            .is_empty()
    ); // sync
}

#[test]
fn fixed_mapping_rejects_translation_changes_and_distinguishes_profiles() {
    let identity = [StorageWindow {
        logical: ByteSpan::ALL,
        space: 0,
        offset: 0,
    }];
    for word in [
        0x7ca0_0124, // mtmsr r5
        0x7ca0_01a4, // mtsr 0,r5
        0x7ca0_29e4, // mtsrin r5,r5
        0x7cb9_03a6, // mtspr SDR1,r5
        0x7cb0_83a6, // mtspr IBAT0U,r5
        0x7cbf_83a6, // mtspr DBAT3L,r5
        0x7c00_2a64, // tlbie r5
        0x4c00_0064, // rfi
    ] {
        // The entire declared inventory matters, including a skipped word.
        let code = code(&[0x4800_0008, word, 0x6000_0000]);
        let image = Image::<PowerPcGekko>::new(&code).prepare().unwrap();
        assert!(
            matches!(
                image.map_storage(&identity, &ALL),
                Err(StorageError::MappingChange(1))
            ),
            "{word:08x}"
        );
    }
    for word in [0x7ca0_04a6, 0x7ca1_03a6, 0x7cb2_e3a6, 0x80a3_0000] {
        // mfsr, mtxer, mtgqr2, lwz
        assert!(!PowerPcGekko::changes_mapping(
            &decode_gekko_word(word, 0x1000).unwrap()
        ));
    }
    for word in [0x7cb0_8ba6, 0x7cbf_8ba6, 0x7cb3_fba6] {
        // IBAT4U, DBAT7L, HID4
        let ins = decode_750cl_word(word, 0x1000).unwrap();
        assert!(PowerPc750Cl::changes_mapping(&ins));
        let code = [(0x1000, ins)];
        let image = Image::<PowerPc750Cl>::new(&code).prepare().unwrap();
        assert!(matches!(
            image.map_storage(&identity, &ALL),
            Err(StorageError::MappingChange(0))
        ));
        assert!(Image::<PowerPcGekko>::new(&code).prepare().is_err());
    }
}

#[test]
fn two_declared_views_of_code_also_protect_the_conditional_store() {
    let code = code(&[0x7c83_012d]); // stwcx. r4,r3,r0
    let image = Image::<PowerPc750Cl>::new(&code).prepare().unwrap();
    let windows = [0x1000, 0x8000_1000].map(|start| StorageWindow {
        logical: span(start, 4),
        space: 7,
        offset: 0,
    });
    let inputs = [(r(3), 0x8000_0ffc), (r(0), 4)];
    let locs = [r(3), r(0)];
    image.verify(ENTRY, &locs, &inputs, &ALL).unwrap();
    let mapped = image.map_storage(&windows, &ALL).unwrap();
    assert!(matches!(
        mapped.verify(ENTRY, &locs, &inputs),
        Err(MappedError::Alias {
            address: 0x8000_1000,
            alias: 0x1000,
            ..
        })
    ));
}

#[test]
fn both_gqr_choices_at_a_join_need_write_permission() {
    let words = [
        0x38a0_0000, // li r5,0
        0x4182_0008, // beq +8
        0x38a0_0004, // li r5,4
        0x7cb2_e3a6, // mtspr GQR2,r5
        0xf023_2000, // psq_st f1,0(r3),0,2
    ];
    let a = analyze(&words, &[(r(3), 0x2000)]);
    let store = (0..5)
        .find(|&i| a.graph().input_index(i) == Some(4))
        .unwrap();
    assert_eq!(operand(&a, store, Write), Err(Error::Unresolved));
    let cases = a.memory_cases(store).unwrap();
    let spans: Vec<_> = cases
        .alternatives()
        .iter()
        .map(|ops| ops[0].bytes.unwrap())
        .collect();
    assert_eq!(spans.len(), 2);
    assert!(spans.contains(&span(0x2000, 2)) && spans.contains(&span(0x2000, 8)));
    a.verify_memory(&Policy {
        writable: &[span(0x2000, 8)],
        ..Policy::default()
    })
    .unwrap();
    assert!(matches!(
        a.verify_memory(&Policy {
            writable: &[span(0x2000, 7)],
            ..Policy::default()
        }),
        Err(Violation::Operand {
            input: 4,
            kind: Write,
            reason: Reason::Outside { .. },
            ..
        })
    ));
}

#[test]
fn link_and_count_registers_are_distinct_full_words() {
    let lr = L::SpecialPurposeRegister(Spr::Link);
    let ctr = L::SpecialPurposeRegister(Spr::Count);
    let code = code(&[
        0x7ca8_03a6, // mtlr r5
        0x7cc9_03a6, // mtctr r6
        0x7c68_02a6, // mflr r3
        0x7c89_02a6, // mfctr r4
        0x7c83_202e, // lwzx r4,r3,r4
    ]);
    let a = RegisterAnalysis::<PowerPc750Cl>::analyze_with_inputs(
        &code,
        ENTRY,
        &[r(3), r(4), r(5), r(6), lr, ctr],
        &[(r(5), 0x3001), (r(6), 3)],
    )
    .unwrap();
    assert_eq!(a.before(4, &r(3)).unwrap().constant, Some(0x3001));
    assert_eq!(a.before(4, &r(4)).unwrap().constant, Some(3));
    assert_eq!(a.memory_operands(4).unwrap()[0].bytes, Ok(span(0x3004, 4)));
    let branch = decode_750cl_word(0x4200_0009, ENTRY.location).unwrap(); // bdnzl +8
    let value = |l| PowerPc750Cl::constant(&branch, &ENTRY, &l, |r| (*r == ctr).then_some(0));
    assert_eq!(value(lr), Some(0x1004));
    assert_eq!(value(ctr), Some(u32::MAX));
}
