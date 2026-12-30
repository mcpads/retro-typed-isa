//! EE Core Instruction Set Manual 6.0, opcode table and operation pages
//! cited below. Input words use GPR 4 ($a0) and GPR 8 ($t0) with fixed
//! expected virtual byte addresses, independent of the encoder.
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{
        Image, ImageError, ImagePart, Policy, Reason, StorageError, StorageWindow, Violation,
    },
};
use r5900::{
    AnalysisPoint, GeneralRegister as R, GeneralStorage, Instruction, Location as L, R5900,
    decode_word,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence,
};

const PC: u32 = 0x8000_1000;
const ENTRY: AnalysisPoint = AnalysisPoint::new(PC);
const LO: L = gpr(R::A0, 0, 4);
const HI: L = gpr(R::A0, 4, 4);

const fn gpr(register: R, byte_offset: u8, byte_len: u8) -> L {
    L::General(GeneralStorage {
        register,
        byte_offset,
        byte_len,
    })
}

fn code(words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let pc = PC + 4 * i as u32;
            (pc, decode_word(*w, pc).unwrap())
        })
        .collect()
}

fn analyze(words: &[u32], regs: &[L], inputs: &[(L, u32)]) -> RegisterAnalysis<R5900> {
    RegisterAnalysis::analyze_with_inputs(&code(words), ENTRY, regs, inputs).unwrap()
}

fn span(first: u32, width: u32) -> ByteSpan {
    ByteSpan::new(first, width).unwrap()
}

fn access(word: u32, base: u32) -> (AccessKind, Result<ByteSpan, Error>) {
    let analysis = analyze(&[word], &[LO], &[(LO, base)]);
    let ops = analysis.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].source.occurrence, AccessOccurrence::Always);
    (ops[0].source.kind, ops[0].bytes)
}

#[test]
fn scalar_signed_offsets_wrap_before_alignment_checks() {
    // pp. 69–84, 97–103, 116–120, LWC1 and SWC1. A negative
    // displacement from 4 reaches the final aligned doubleword.
    for (word, kind, size) in [
        (0x8088_fff4, Read, 1),
        (0x9088_fff4, Read, 1),
        (0x8488_fff4, Read, 2),
        (0x9488_fff4, Read, 2),
        (0x8c88_fff4, Read, 4),
        (0x9c88_fff4, Read, 4),
        (0xdc88_fff4, Read, 8),
        (0xc488_fff4, Read, 4),
        (0xa088_fff4, Write, 1),
        (0xa488_fff4, Write, 2),
        (0xac88_fff4, Write, 4),
        (0xfc88_fff4, Write, 8),
        (0xe488_fff4, Write, 4),
    ] {
        assert_eq!(access(word, 4), (kind, Ok(span(0xffff_fff8, size))));
    }
    assert_eq!(access(0xac88_0001, u32::MAX), (Write, Ok(span(0, 4))));
    assert_eq!(access(0xac88_0000, u32::MAX), (Write, Err(Error::Overflow)));
    assert_eq!(
        access(0xdc88_0000, 0x104),
        (
            Read,
            Err(Error::Misaligned {
                address: 0x104,
                alignment: 8
            })
        )
    );
    assert_eq!(
        access(0xe488_0002, 0x104),
        (
            Write,
            Err(Error::Misaligned {
                address: 0x106,
                alignment: 4
            })
        )
    );
}

#[test]
fn cpu_quadwords_mask_after_addition_cop2_quadwords_require_alignment() {
    // EE pp. 141, 287 vs VU pp. 236, 239. Base+3 crosses a block boundary.
    for (cpu, vu, kind) in [
        (0x7888_0003, 0xd888_0003, Read),
        (0x7c88_0003, 0xf888_0003, Write),
    ] {
        assert_eq!(access(cpu, 0x10fe), (kind, Ok(span(0x1100, 16))));
        assert_eq!(
            access(vu, 0x10fe),
            (
                kind,
                Err(Error::Misaligned {
                    address: 0x1101,
                    alignment: 16
                })
            )
        );
        assert_eq!(access(vu, 0x10fd), (kind, Ok(span(0x1100, 16))));
        assert_eq!(access(cpu, 0xffff_fffc), (kind, Ok(span(0xffff_fff0, 16))));
    }
}

#[test]
fn little_endian_merges_authorize_only_the_selected_bytes() {
    // pp. 72–75, 80–83, 99–102 and 117–120. EA=1005h in both widths.
    for (load, store, first, len) in [
        (0x8888_fffd, 0xa888_fffd, 0x1004, 2), // LWL/SWL
        (0x9888_fffd, 0xb888_fffd, 0x1005, 3), // LWR/SWR
        (0x6888_fffd, 0xb088_fffd, 0x1000, 6), // LDL/SDL
        (0x6c88_fffd, 0xb488_fffd, 0x1005, 3), // LDR/SDR
    ] {
        let selected = span(first, len);
        assert_eq!(access(load, 0x1008), (Read, Ok(selected)));
        assert_eq!(access(store, 0x1008), (Write, Ok(selected)));
        let a = analyze(&[store], &[LO], &[(LO, 0x1008)]);
        let allow = Policy {
            writable: &[selected],
            ..Policy::default()
        };
        a.verify_memory(&allow).unwrap();
        let block = Policy {
            protected: &[span(0x1005, 1)],
            ..allow
        };
        assert!(matches!(
            a.verify_memory(&block),
            Err(Violation::Operand {
                kind: Write,
                reason: Reason::Protected {
                    address: 0x1005,
                    ..
                },
                ..
            })
        ));
    }
}

#[test]
fn only_two_disjoint_physical_words_are_trackable_and_zero_is_immutable() {
    let code = code(&[0x8c00_fffc]); // LW $zero,-4($zero) still reads memory.
    let zero = [gpr(R::ZERO, 0, 4), gpr(R::ZERO, 4, 4)];
    let a = RegisterAnalysis::<R5900>::analyze(&code, ENTRY, &zero).unwrap();
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Ok(span(0xffff_fffc, 4))
    );
    for r in zero {
        assert_eq!(a.after(0, &r).unwrap().constant, Some(0));
        assert!(matches!(
            RegisterAnalysis::<R5900>::analyze_with_inputs(&code, ENTRY, &zero, &[(r, 0)]),
            Err(AnalysisError::Input(0))
        ));
    }
    for (offset, len) in [(0, 1), (0, 8), (0, 16), (1, 4), (8, 4), (12, 4)] {
        let wide = gpr(R::A0, offset, len);
        assert!(matches!(
            RegisterAnalysis::<R5900>::analyze(&code, ENTRY, &[LO, wide]),
            Err(AnalysisError::Register(1))
        ));
    }
    let upper = analyze(&[0xac88_0000], &[HI], &[(HI, 0x1000)]);
    assert_eq!(
        upper.memory_operands(0).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}

fn words_after(a: &RegisterAnalysis<R5900>, i: usize) -> (Option<u32>, Option<u32>) {
    (
        a.after(i, &LO).unwrap().constant,
        a.after(i, &HI).unwrap().constant,
    )
}

#[test]
fn word_arithmetic_needs_proven_sign_extension_but_doubleword_arithmetic_does_not() {
    // EE pp. 26, 49 and 78. ADDIU requires a WordValue. DADDIU only
    // borrows into the high half, so the two answers differ in bits 63..32.
    let word = [0x3c04_8000, 0x2484_ffff, 0xa088_0000];
    let double = [0x3c04_8000, 0x6484_ffff, 0xa088_0000];
    let a = analyze(&word, &[LO, HI], &[]);
    assert_eq!(words_after(&a, 0), (Some(0x8000_0000), Some(u32::MAX)));
    assert_eq!(words_after(&a, 1), (Some(0x7fff_ffff), Some(0)));
    assert_eq!(
        words_after(&analyze(&double, &[LO, HI], &[]), 1),
        (Some(0x7fff_ffff), Some(u32::MAX))
    );
    let mem = |words: &[u32]| analyze(words, &[LO], &[]).memory_operands(2).unwrap()[0].bytes;
    assert_eq!(mem(&word), Err(Error::Unresolved));
    assert_eq!(mem(&double), Ok(span(0x7fff_ffff, 1)));
    // Explicitly inconsistent sign extension cannot justify the same ADDIU.
    let invalid = analyze(&word[1..], &[LO, HI], &[(LO, 0x8000_0000), (HI, 0)]);
    assert_eq!(words_after(&invalid, 0), (None, None));
    // SLL by zero (p. 104) accepts that exact input and normalizes the sign.
    let corrected = analyze(
        &[0x0004_2000, word[1]],
        &[LO, HI],
        &[(LO, 0x8000_0000), (HI, 0)],
    );
    assert_eq!(words_after(&corrected, 1), (Some(0x7fff_ffff), Some(0)));
    let upper = analyze(&[0x3c04_ffff, 0x3484_fff0, 0x2484_0020], &[LO, HI], &[]);
    assert_eq!(words_after(&upper, 2), (Some(0x10), Some(0)));
}

#[test]
fn disjoint_high_input_and_shifted_result_cannot_leak_a_stale_pointer() {
    let input = [(LO, 0xaaaa_0000), (HI, 0x39)];
    // DSRL32 $a0,$a0,0 takes the high word. DSLL32 moves it back.
    let a = analyze(&[0x0004_203e, 0x0004_203c], &[LO, HI], &input);
    assert_eq!(words_after(&a, 0), (Some(0x39), Some(0)));
    assert_eq!(words_after(&a, 1), (Some(0), Some(0x39)));
    // LWR reads only some bytes. MOVZ may not write. QMFC2 replaces
    // all 128 bits. None establishes the next address.
    for ins in [0x9804_fffe, 0x0105_200a, 0x4824_1000, 0x7109_24a9] {
        let a = analyze(&[ins, 0xac88_0000], &[LO, HI], &input);
        assert_eq!(words_after(&a, 0), (None, None));
        assert_eq!(
            a.memory_operands(1).unwrap()[0].bytes,
            Err(Error::Unresolved)
        );
    }
    // An ordinary load reads its address before replacing the destination.
    let a = analyze(&[0x8c84_0004, 0xac88_0000], &[LO, HI], &input);
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Ok(span(0xaaaa_0004, 4))
    );
    assert_eq!(
        a.memory_operands(1).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}

#[test]
fn executed_slot_sees_link_and_untaken_likely_branch_annuls_the_slot() {
    // JAL / SW $t0,4($ra). Link is zero_extend(PC+8) even for high PC.
    let ra = [gpr(R::RA, 0, 4), gpr(R::RA, 4, 4)];
    let link = analyze(&[0x0c00_0c00, 0xafe8_0004], &ra, &[]);
    assert_eq!(link.before(1, &ra[0]).unwrap().constant, Some(PC + 8));
    assert_eq!(link.before(1, &ra[1]).unwrap().constant, Some(0));
    assert_eq!(
        link.memory_operands(1).unwrap()[0].bytes,
        Ok(span(PC + 12, 4))
    );
    // BNE vs BNEL $zero,$zero: only the first executes this unresolved store.
    let mandatory = analyze(&[0x1400_0001, 0xac88_0000, 0], &[], &[]);
    assert!(matches!(
        mandatory.verify_memory(&Policy::default()),
        Err(Violation::Operand {
            input: 1,
            reason: Reason::Address(Error::Unresolved),
            ..
        })
    ));
    let skipped = analyze(&[0x5400_0001, 0xac88_0000, 0], &[], &[]);
    skipped.verify_memory(&Policy::default()).unwrap();
    // An executed branch slot cannot contain SYNC (EE User's Manual p. 25).
    let invalid = code(&[0x1000_0001, 0x0000_000f, 0]);
    assert!(matches!(
        RegisterAnalysis::<R5900>::analyze(&invalid, ENTRY, &[]),
        Err(AnalysisError::Flow(_))
    ));
}

#[test]
fn cache_vu_local_and_microprogram_operations_do_not_vanish() {
    for (word, direction) in [
        (0xbc1a_0000, Write), // CACHE DHIN
        (0xcc00_0000, Write), // PREF
        (0x4be2_237c, Read),  // VLQI.xyzw
        (0x4be2_237d, Write), // VSQI.xyzw
        (0x4a00_0038, Write), // VCALLMS
        (0x4a00_d839, Write), // VCALLMSR
        (0x48c8_f800, Write), // CTC2 CMSAR1 may start VU1
    ] {
        assert_eq!(access(word, 0), (direction, Err(Error::Unsupported)));
    }
    // Inactive transfer fields leave only the address-register update.
    let a = analyze(&[0x4a02_237c], &[], &[]);
    assert!(a.memory_operands(0).unwrap().is_empty());
}

#[test]
fn fixed_windows_exclude_translation_changes_in_the_whole_inventory() {
    let windows = [StorageWindow {
        logical: span(PC, 4),
        space: 0,
        offset: 0,
    }];
    let policy = Policy::default();
    for word in [
        0x4200_0001, // TLBR overwrites ASID
        0x4200_0002, // TLBWI
        0x4200_0006, // TLBWR
        0x4200_0018, // ERET
        0x4088_5000, // MTC0 EntryHi
        0x4088_6000, // MTC0 Status
    ] {
        let input = code(&[word]);
        let image = Image::<R5900>::new(&input).prepare().unwrap();
        assert_eq!(
            image.map_storage(&windows, &policy).unwrap_err(),
            StorageError::MappingChange(0)
        );
    }
    for word in [0x4200_0008, 0x4008_5000] {
        // TLBP and MFC0 EntryHi
        let input = code(&[word]);
        let image = Image::<R5900>::new(&input).prepare().unwrap();
        image.map_storage(&windows, &policy).unwrap();
    }
    // BEQ $zero,$zero,+2 skips the TLBR. A prepared image may have
    // other entries, so its fixed windows still cover the full inventory.
    let input = code(&[0x1000_0002, 0, 0x4200_0001, 0]);
    let image = Image::<R5900>::new(&input).prepare().unwrap();
    let analysis = image.verify(ENTRY, &[], &[], &policy).unwrap();
    assert_eq!(analysis.graph().input_index(2), Some(3));
    let whole = [StorageWindow {
        logical: span(PC, 16),
        ..windows[0]
    }];
    assert_eq!(
        image.map_storage(&whole, &policy).unwrap_err(),
        StorageError::MappingChange(2)
    );
}

#[test]
fn quadword_alignment_can_bring_a_store_back_into_placed_code() {
    let input = code(&[0x7c88_000f]); // SQ $t0,15($a0)
    let policy = Policy {
        writable: &[span(PC, 16)],
        ..Policy::default()
    };
    let image = Image::<R5900>::new(&input).prepare().unwrap();
    assert!(matches!(
        image.verify(ENTRY, &[LO], &[(LO, PC)], &policy),
        Err(ImageError::Write {
            input: 0,
            part: ImagePart::Instruction(0),
            address: PC,
            ..
        })
    ));
}

#[test]
fn each_word_uses_the_same_incoming_registers_for_result_and_carry() {
    let b = gpr(R::A1, 0, 4);
    let high_b = gpr(R::A1, 4, 4);
    let regs = [LO, HI, b, high_b];
    let run = |word, high| {
        // -8 + 17 carries out of the low word. A nonzero high word on
        // the second input violates the ADDU/SUBU WordValue condition.
        let inputs = [(LO, 0xffff_fff8), (HI, u32::MAX), (b, 17), (high_b, high)];
        words_after(&analyze(&[word], &regs, &inputs), 0)
    };
    assert_eq!(run(0x0085_2021, 0), (Some(9), Some(0))); // ADDU
    assert_eq!(run(0x0085_2023, 0), (Some(0xffff_ffe7), Some(u32::MAX))); // SUBU
    for word in [0x0085_2021, 0x0085_2023] {
        assert_eq!(run(word, 0x1234), (None, None));
    }
    assert_eq!(run(0x0085_202d, 0x1234), (Some(9), Some(0x1234))); // DADDU
    assert_eq!(
        run(0x0085_202f, 0x1234),
        (Some(0xffff_ffe7), Some(0xffff_edcb))
    ); // DSUBU
    for (word, lo, hi) in [
        (0x0085_2024, 0x10, 0x1234),             // AND
        (0x0085_2025, 0xffff_fff9, u32::MAX),    // OR
        (0x0085_2026, 0xffff_ffe9, 0xffff_edcb), // XOR
        (0x0085_2027, 6, 0),                     // NOR
        (0x3084_00ff, 0xf8, 0),                  // ANDI
        (0x3884_000f, 0xffff_fff7, u32::MAX),    // XORI
        (0x00a0_200a, 17, 0x1234),               // MOVZ with a zero condition register
        (0x0004_2042, 0x7fff_fffc, 0),           // SRL 1
        (0x0004_2043, 0xffff_fffc, u32::MAX),    // SRA 1
        (0x0004_2078, 0xffff_fff0, u32::MAX),    // DSLL 1
        (0x0004_207a, 0xffff_fffc, 0x7fff_ffff), // DSRL 1
        (0x0004_207b, 0xffff_fffc, u32::MAX),    // DSRA 1
        (0x0004_207f, u32::MAX, u32::MAX),       // DSRA32 1
    ] {
        assert_eq!(run(word, 0x1234), (Some(lo), Some(hi)), "{word:08x}");
    }
}

#[test]
fn declared_kernel_views_protect_a_store_through_the_uncached_alias() {
    use program_analysis::memory::{MappedError, StorageTarget};
    const UNCACHED: u32 = 0xa000_1000;
    let input = code(&[0xac88_0000]); // SW $t0,0($a0)
    let image = Image::<R5900>::new(&input).prepare().unwrap();
    let policy = Policy {
        writable: &[span(UNCACHED, 4)],
        ..Policy::default()
    };
    let windows = [PC, UNCACHED].map(|address| StorageWindow {
        logical: span(address, 4),
        space: 2,
        offset: 0x1000,
    });
    image
        .verify(ENTRY, &[LO], &[(LO, UNCACHED)], &policy)
        .unwrap();
    let mapped = image.map_storage(&windows, &policy).unwrap();
    assert!(matches!(
        mapped.verify(ENTRY, &[LO], &[(LO, UNCACHED)]),
        Err(MappedError::Alias {
            address: UNCACHED,
            alias: PC,
            target: StorageTarget::Image(ImagePart::Instruction(0)),
            ..
        })
    ));
}

// EE pp. 87–88. MOVN/Z t0,a1,a0. A nonzero high half is sufficient,
// but a zero low half alone proves neither outcome.
#[test]
fn conditional_moves_select_doublewords() {
    let src = [gpr(R::A1, 0, 4), gpr(R::A1, 4, 4)];
    let dst = [gpr(R::T0, 0, 4), gpr(R::T0, 4, 4)];
    let locations = [LO, HI, src[0], src[1], dst[0], dst[1]];
    for (input, zero) in [
        (vec![(LO, 0)], None),
        (vec![(HI, 1)], Some(false)),
        (vec![(LO, 1)], Some(false)),
        (vec![(LO, 0), (HI, 0)], Some(true)),
    ] {
        for (op, on_zero) in [(0x00a4_400b, false), (0x00a4_400a, true)] {
            let mut seed = vec![(src[0], 11), (src[1], 12), (dst[0], 21), (dst[1], 22)];
            seed.extend(&input);
            let a = analyze(&[op], &locations, &seed);
            let g = a.guarded();
            for (i, l) in dst.iter().enumerate() {
                let value = zero.map(|z| vec![(if z == on_zero { 11 } else { 21 }) + i as u32]);
                assert_eq!(g.values_after(0, l), value);
            }
        }
    }
    // MOVZ t0,a0,a0. Only the zero completion can supply the source.
    let a = analyze(&[0x0084_400a], &locations, &[(dst[0], 0), (dst[1], 1)]);
    let g = a.guarded();
    assert_eq!(g.values_after(0, &dst[0]), Some(vec![0]));
    assert_eq!(g.values_after(0, &dst[1]), None);
}

#[test]
fn equal_registers_and_zero_have_fixed_meanings() {
    for (word, taken) in [
        (0x1084_0002, true),
        (0x5484_0002, false),
        (0x0401_0002, true),
        (0x1c00_0002, false),
    ] {
        let a = analyze(&[word, 0, 0, 0], &[], &[]);
        assert_eq!(a.guarded().branch_taken(0), Some(taken));
    }
    for part in [gpr(R::ZERO, 0, 4), gpr(R::ZERO, 4, 4)] {
        let a = analyze(&[0], &[part], &[]);
        let mut cert = a.guarded().certificate();
        cert.check(&a, &Policy::default()).unwrap();
        cert.states[0][0].values[0] = Some(vec![0, 1]);
        assert!(cert.check(&a, &Policy::default()).is_err());
    }
}
