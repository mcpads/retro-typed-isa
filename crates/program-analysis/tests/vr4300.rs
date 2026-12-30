//! Independent instruction words and byte boundaries from NEC VR43xx
//! U10504EJ7V0UM00, pp. 41–42, 95, 128 and Chapters 16 and 17.
#![cfg(feature = "vr4300")]
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis, RegisterProfile,
    alignment::Error::{self, Misaligned, Overflow, Unresolved, Unsupported},
    memory::{
        AllowedExit, CompletionError, ExitSite, Image, ImageAddress, ImageContract, ImageEntry,
        ImageError, MappedError, MemoryProfile, Policy, Reason, StorageError, StorageWindow,
        Violation,
    },
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always, Conditional},
};
use vr4300::{
    AnalysisPoint as At, Cp0Register, GeneralRegister as R, Instruction as I, Location as L,
    Location::GeneralRegister as G, StatusFr, Vr4300Fr0 as Fr0, Vr4300Fr1 as Fr1, decode_word,
};

const PC: u64 = 0xffff_ffff_8000_1000;
const BASE: L = G(R::A0);
const TEMP: L = G(R::T0);

fn span(address: u32, width: u32) -> ByteSpan {
    ByteSpan::new(address, width).unwrap()
}

fn code(pc: u64, words: &[u32]) -> Vec<(u64, I)> {
    words
        .iter()
        .enumerate()
        .map(|(index, &word)| {
            let at = pc + 4 * index as u64;
            (at, decode_word(word, at, StatusFr::Zero).unwrap())
        })
        .collect()
}

fn analyze(words: &[u32], inputs: &[(L, u32)]) -> RegisterAnalysis<Fr0> {
    RegisterAnalysis::analyze_with_inputs(
        &code(PC, words),
        At::new(PC),
        &[BASE, TEMP, G(R::RA)],
        inputs,
    )
    .unwrap()
}

type Effect = (AccessKind, AccessOccurrence, Result<ByteSpan, Error>);

fn effect<S>(word: u32, fr: StatusFr, base: Option<u32>) -> Effect
where
    S: MemoryProfile<Instruction = I, Location = L, CodeLocation = u64, AnalysisPoint = At>,
{
    let ins = decode_word(word, PC, fr).unwrap();
    let inputs = base.map(|value| (BASE, value));
    let a = RegisterAnalysis::<S>::analyze_with_inputs(
        &[(PC, ins)],
        At::new(PC),
        &[BASE],
        inputs.as_slice(),
    )
    .unwrap();
    let operands = a.memory_operands(0).unwrap();
    let [op] = operands.as_slice() else {
        panic!("expected one operand for {word:#x}")
    };
    (op.source.kind, op.source.occurrence, op.bytes)
}

fn both(word: u32, base: Option<u32>, expected: Effect) {
    assert_eq!(
        effect::<Fr0>(word, StatusFr::Zero, base),
        expected,
        "FR0 {word:#x}"
    );
    assert_eq!(
        effect::<Fr1>(word, StatusFr::One, base),
        expected,
        "FR1 {word:#x}"
    );
}

#[test]
fn integer_linked_and_coprocessor_widths() {
    for (op, size, kind) in [
        (0x20, 1, Read),
        (0x24, 1, Read),
        (0x21, 2, Read),
        (0x25, 2, Read),
        (0x23, 4, Read),
        (0x27, 4, Read),
        (0x37, 8, Read),
        (0x28, 1, Write),
        (0x29, 2, Write),
        (0x2b, 4, Write),
        (0x3f, 8, Write),
        (0x30, 4, Read),
        (0x34, 8, Read),
        (0x38, 4, Write),
        (0x3c, 8, Write),
        (0x31, 4, Read),
        (0x32, 4, Read),
        (0x35, 8, Read),
        (0x36, 8, Read),
        (0x39, 4, Write),
        (0x3a, 4, Write),
        (0x3d, 8, Write),
        (0x3e, 8, Write),
    ] {
        let word = (op << 26) | 0x0088_fff8; // rt = 8, -8(a0)
        let occurs = if matches!(op, 0x38 | 0x3c) {
            Conditional
        } else {
            Always
        };
        both(word, None, (kind, occurs, Err(Unresolved)));
        for lane in 0..size {
            let address = 0x8000_0000 + lane;
            let result = if lane == 0 {
                Ok(span(address, size))
            } else {
                Err(Misaligned {
                    address,
                    alignment: size,
                })
            };
            both(word, Some(address + 8), (kind, occurs, result));
        }
    }
    // Odd transfer registers select a half in FR0. An odd doubleword
    // transfer in that mode would not name a complete aligned pair.
    both(0xc489_0000, Some(0), (Read, Always, Ok(span(0, 4))));
    for (word, kind) in [(0xd489_0000, Read), (0xf489_0000, Write)] {
        assert!(decode_word(word, PC, StatusFr::Zero).is_err());
        assert_eq!(
            effect::<Fr1>(word, StatusFr::One, Some(0)),
            (kind, Always, Ok(span(0, 8)))
        );
    }
}

#[test]
fn native_big_endian_left_and_right_select_opposite_ends() {
    // The last word and doubleword of the high virtual window. The
    // left instruction starts at the addressed byte, the right ends there.
    for (left, right, size, kind) in [
        (0x22, 0x26, 4, Read),
        (0x2a, 0x2e, 4, Write),
        (0x1a, 0x1b, 8, Read),
        (0x2c, 0x2d, 8, Write),
    ] {
        let first = u32::MAX - (size - 1);
        for lane in 0..size {
            let at = first + lane;
            let fields = 0x0008_0000 | (at & 0xffff); // negative offset from r0
            both(
                (left << 26) | fields,
                None,
                (kind, Always, Ok(span(at, size - lane))),
            );
            both(
                (right << 26) | fields,
                None,
                (kind, Always, Ok(span(first, lane + 1))),
            );
        }
    }
}

#[test]
fn displacement_wraps_at_64_bits_but_each_span_must_fit_the_window() {
    for (base, offset, result) in [
        (u32::MAX, 1, Ok(span(0, 1))),
        (0, 0xffff, Ok(span(u32::MAX, 1))),
        (0x8000_8000, 0x8000, Ok(span(0x8000_0000, 1))),
        (0x7fff_8000, 0x7fff, Ok(span(0x7fff_ffff, 1))),
        (0x8000_0000, 0xffff, Err(Overflow)),
        (0x7fff_ffff, 1, Err(Overflow)),
    ] {
        both(0x8088_0000 | offset, Some(base), (Read, Always, result));
    }
    for base in [0x7fff_fffe, 0xffff_fffe] {
        both(0xac88_0000, Some(base), (Write, Always, Err(Overflow)));
    }
    // Selecting the first or last byte of a merge cannot rescue an
    // unrepresentable effective address.
    both(
        0x6c88_0001,
        Some(0x7fff_ffff),
        (Read, Always, Err(Overflow)),
    );
    both(
        0xb088_ffff,
        Some(0x8000_0000),
        (Write, Always, Err(Overflow)),
    );
}

#[test]
fn word_results_are_sign_extended_and_doublewords_must_fit_in_full() {
    let last = |word| {
        let a = analyze(&[word], &[(BASE, 0x7fff_ffff), (TEMP, 1)]);
        a.after(0, &TEMP).unwrap().constant
    };
    for (word, expected) in [
        (0x2488_0001, Some(0x8000_0000)), // ADDIU
        (0x2088_0001, None),              // ADDI overflow
        (0x6488_0001, None),              // DADDIU
        (0x6088_0001, None),              // DADDI
        (0x0088_4021, Some(0x8000_0000)), // ADDU
        (0x0088_402d, None),              // DADDU
        (0x0088_402f, Some(0x7fff_fffe)), // DSUBU
        (0x0088_4004, Some(0x8000_0000)), // SLLV by 31
        (0x0088_4014, None),              // DSLLV by 63
        (0x2c88_ffff, Some(1)),           // SLTIU against sign-extended -1
    ] {
        assert_eq!(last(word), expected, "{word:#x}");
    }
    for (word, expected) in [
        (0x0008_403e, None),              // DSRL32 by 32 leaves positive 0xffffffff
        (0x0008_407e, Some(0x7fff_ffff)), // DSRL32 by 33
        (0x0008_403f, Some(u32::MAX)),    // DSRA32 by 32
    ] {
        let a = analyze(&[0x6408_ffff, word], &[]);
        assert_eq!(a.after(0, &TEMP).unwrap().constant, Some(u32::MAX));
        assert_eq!(a.after(1, &TEMP).unwrap().constant, expected);
    }
    for (word, bytes) in [
        (0x2508_0001, Ok(span(0x8000_0000, 4))),
        (0x6508_0001, Err(Unresolved)),
    ] {
        let a = analyze(&[0x3c08_7fff, 0x3508_ffff, word, 0xad00_0000], &[]);
        assert_eq!(a.memory_operands(3).unwrap()[0].bytes, bytes);
        let policy = Policy {
            writable: &[span(0x8000_0000, 4)],
            ..Policy::default()
        };
        assert_eq!(
            a.verify_memory(&policy),
            bytes.map(|_| ()).map_err(|e| Violation::Operand {
                input: 3,
                operand: 0,
                kind: Write,
                reason: Reason::Address(e),
            })
        );
    }
}

#[test]
fn zero_is_immutable_and_loads_discard_old_facts_immediately() {
    let zero = G(R::ZERO);
    let words = code(PC, &[0x2400_0001, 0x8c00_0004]); // ADDIU and LW to zero
    let a = RegisterAnalysis::<Fr1>::analyze(&words, At::new(PC), &[zero]).unwrap();
    assert_eq!(a.entry_constant(&zero), Some(0));
    assert_eq!(a.after(1, &zero).unwrap().constant, Some(0));
    assert_eq!(a.memory_operands(1).unwrap()[0].bytes, Ok(span(4, 4)));
    // A known sign-extended input is allowed. An unbound 64-bit GPR
    // cannot serve as a symbolic base in the shared 32-bit domain.
    assert!(Fr0::accepts_input(&At::new(PC), &BASE, 0x8000_0000));
    assert!(!Fr0::entry_base(&BASE));
    for seed in [0, 1] {
        assert!(!Fr1::accepts_input(&At::new(PC), &zero, seed));
        assert!(matches!(
            RegisterAnalysis::<Fr1>::analyze_with_inputs(
                &words,
                At::new(PC),
                &[zero],
                &[(zero, seed)],
            ),
            Err(AnalysisError::Input(0))
        ));
    }
    assert!(matches!(
        RegisterAnalysis::<Fr0>::analyze(&words, At::new(PC), &[L::Cp0(Cp0Register::Status)],),
        Err(AnalysisError::Register(0))
    ));
    // LW a0,0(zero) followed immediately by SW t0,0(a0).
    let a = analyze(&[0x8c04_0000, 0xac88_0000], &[(BASE, 8)]);
    assert!(a.pending_reads().is_empty());
    assert_eq!(a.memory_operands(1).unwrap()[0].bytes, Err(Unresolved));
}

#[test]
fn conditional_store_requires_permission_even_without_a_known_reservation() {
    let a = analyze(&[0xf088_0000], &[(BASE, 0x100), (TEMP, 9)]); // SCD
    assert_eq!(a.after(0, &TEMP).unwrap().constant, None);
    let policy = Policy {
        writable: &[span(0x100, 8)],
        protected: &[span(0x107, 1)],
        ..Policy::default()
    };
    assert_eq!(
        a.verify_memory(&policy),
        Err(Violation::Operand {
            input: 0,
            operand: 0,
            kind: Write,
            reason: Reason::Protected {
                region: 0,
                address: 0x107
            },
        })
    );
}

#[test]
fn slots_observe_the_full_link_and_reject_invalid_pairs() {
    for (pc, result) in [
        (PC, Ok(span(0x8000_1008, 4))),
        (0x7fff_fff8, Err(Unresolved)),
    ] {
        // JALR ra,a0 / SW t0,0(ra)
        let words = code(pc, &[0x0080_f809, 0xafe8_0000]);
        let a = RegisterAnalysis::<Fr1>::analyze(&words, At::new(pc), &[G(R::RA)]).unwrap();
        assert_eq!(a.memory_operands(1).unwrap()[0].bytes, result);
    }
    for slot in [0x4200_0018, 0x1000_0001, 0x4088_6000] {
        // ERET, BEQ, MTC0 Status
        let words = code(PC, &[0x1000_0001, slot, 0]);
        assert!(RegisterAnalysis::<Fr1>::analyze(&words, At::new(PC), &[]).is_err());
    }
}

#[test]
fn likely_annulment_preserves_both_addresses_at_a_join() {
    // BEQL a0,zero,+1 / ADDIU t0,t0,8 / SW zero,0(t0)
    let a = analyze(&[0x5080_0001, 0x2508_0008, 0xad00_0000], &[(TEMP, 0x100)]);
    let join = a
        .graph()
        .facts()
        .instructions()
        .iter()
        .position(|item| item.point.location == PC + 8)
        .unwrap();
    let cases = a.memory_cases(join).unwrap();
    let mut starts = cases
        .alternatives()
        .iter()
        .map(|ops| ops[0].bytes.unwrap().first())
        .collect::<Vec<_>>();
    starts.sort_unstable();
    assert_eq!(starts, [0x100, 0x108]);
    for address in [0x103, 0x10b] {
        let policy = Policy {
            writable: &[span(0x100, 12)],
            protected: &[span(address, 1)],
            ..Policy::default()
        };
        assert!(matches!(a.verify_memory(&policy), Err(Violation::Operand {
            input: 2, reason: Reason::Protected {address: n, ..}, ..
        }) if n == address));
    }
}

#[test]
fn image_checks_both_endpoints_and_external_exits() {
    for (pc, width, expected) in [
        (PC, 0, None),
        (0, 0x8000_0000, Some(span(0, 0x8000_0000))),
        (0, 0x8000_0001, None),
        (0x7fff_ffff, 1, Some(span(0x7fff_ffff, 1))),
        (0x7fff_ffff, 2, None),
        (0xffff_ffff_8000_0000, 4, Some(span(0x8000_0000, 4))),
        (u64::MAX - 3, 4, Some(span(0xffff_fffc, 4))),
        (u64::MAX - 3, 5, None),
        (0x0000_0000_8000_1000, 4, None),
        (0xffff_ffff_0000_1000, 4, None),
    ] {
        assert_eq!(pc.instruction_bytes(width), expected, "{pc:#x}");
    }
    let words = [
        (PC, code(PC, &[0])[0].1),
        (0x8000_2000, code(0x8000_2000, &[0])[0].1),
    ];
    assert!(matches!(
        Image::<Fr0>::new(&words).prepare(),
        Err(ImageError::Analysis(AnalysisError::Encoding(1)))
    ));
    let edge = 0x7fff_fffc;
    let words = code(edge, &[0]);
    let image = Image::<Fr0>::new(&words).prepare().unwrap();
    let entry = ImageEntry {
        point: At::new(edge),
        locations: &[],
        inputs: &[],
    };
    let site = ExitSite {
        entry: 0,
        input: 0,
        slot_owner: None,
    };
    let contract = ImageContract {
        exits: &[(site, AllowedExit::External(At::new(edge + 4)))],
        old_reads: &[],
    };
    assert!(matches!(
        image.verify_complete(&[entry], &Policy::default(), &contract),
        Err(CompletionError::Target(s)) if s == site
    ));
}

#[test]
fn storage_windows_detect_a_write_through_another_virtual_address() {
    let words = code(PC, &[0xac88_0000]);
    let image = Image::<Fr0>::new(&words).prepare().unwrap();
    let windows = [0x8000_1000, 0xa000_1000].map(|address| StorageWindow {
        logical: span(address, 4),
        space: 0,
        offset: 0x1000,
    });
    let policy = Policy {
        writable: &[span(0x8000_1000, 4), span(0xa000_1000, 4)],
        ..Policy::default()
    };
    let check = |address| image.verify(At::new(PC), &[BASE], &[(BASE, address)], &policy);
    assert!(matches!(
        check(0x8000_1000),
        Err(ImageError::Write { input: 0, .. })
    ));
    assert!(check(0xa000_1000).is_ok());
    let mapped = image.map_storage(&windows, &policy).unwrap();
    assert!(matches!(
        mapped.verify(At::new(PC), &[BASE], &[(BASE, 0xa000_1000)]),
        Err(MappedError::Alias {
            address: 0xa000_1000,
            alias: 0x8000_1000,
            ..
        })
    ));
}

#[test]
fn system_effects_are_explicit_and_mapping_changes_block_fixed_windows() {
    for (word, kind) in [
        (0xbc80_0000, Write), // CACHE
        (0x4200_0001, Read),  // TLBR
        (0x4200_0002, Write), // TLBWI
        (0x4200_0006, Write), // TLBWR
        (0x4200_0008, Read),  // TLBP
    ] {
        both(word, Some(0), (kind, Always, Err(Unsupported)));
    }
    assert!(
        analyze(&[0x0000_000f], &[])
            .memory_operands(0)
            .unwrap()
            .is_empty()
    ); // SYNC
    for word in [
        0x4088_5000,
        0x40a8_5000, // MTC0 / DMTC0 EntryHi
        0x4088_6000,
        0x4088_8000, // MTC0 Status / Config
        0x4200_0001,
        0x4200_0002,
        0x4200_0006,
        0x4200_0018, // TLBR / TLBWI / TLBWR / ERET
    ] {
        let words = code(PC, &[0x0000_000d, word]); // Unreached after BREAK
        let image = Image::<Fr1>::new(&words).prepare().unwrap();
        assert!(
            matches!(
                image.map_storage(&[], &Policy::default()),
                Err(StorageError::MappingChange(1))
            ),
            "{word:#x}"
        );
    }
}

// BEQL a0,zero,+1 targets the very PC reached on an annulled miss.
// Every path reaches pc+8, but an alias of code may be written only on a hit.
#[test]
fn likely_slot_alias_at_a_shared_destination() {
    let body = code(PC, &[0x5080_0001, 0xad00_0000, 0]); // SW zero,0(t0)
    let policy = Policy {
        writable: &[span(0x2000, 4)],
        ..Policy::default()
    };
    let image = Image::<Fr0>::new(&body).prepare().unwrap();
    let mapped = image
        .map_storage(
            &[
                StorageWindow {
                    logical: span(PC as u32, 12),
                    space: 0,
                    offset: 0,
                },
                StorageWindow {
                    logical: span(0x2000, 4),
                    space: 0,
                    offset: 4,
                },
            ],
            &policy,
        )
        .unwrap();
    for value in [None, Some(0), Some(1)] {
        let mut inputs = vec![(TEMP, 0x2000)];
        if let Some(n) = value {
            inputs.push((BASE, n));
        }
        let entry = ImageEntry {
            point: At::new(PC),
            locations: &[BASE, TEMP],
            inputs: &inputs,
        };
        let a = image
            .verify_guarded(entry.point, entry.locations, &inputs, &policy)
            .unwrap();
        let g = a.guarded();
        let node = |input| {
            (0..3)
                .find(|&i| a.graph().input_index(i) == Some(input))
                .unwrap()
        };
        let safe = value == Some(1);
        assert_eq!(g.branch_taken(node(0)), value.map(|n| n == 0));
        assert_eq!(g.reachable(node(1)), !safe);
        assert!(g.reachable(node(2)));
        assert_eq!(
            mapped
                .verify_guarded(entry.point, entry.locations, &inputs)
                .is_ok(),
            safe
        );
        assert_eq!(
            mapped.check_certificate(&entry, &g.certificate()).is_ok(),
            safe
        );
    }
}

#[test]
fn owner_is_sampled_before_the_slot_and_cannot_be_relabelled() {
    // BLTZ a0,+2 / ORI a0,zero,1. The slot overwrites the source.
    let a = analyze(&[0x0480_0002, 0x3404_0001, 0, 0], &[(BASE, 0x8000_0000)]);
    let g = a.guarded();
    let node = |input| {
        (0..4)
            .find(|&i| a.graph().input_index(i) == Some(input))
            .unwrap()
    };
    assert!(!g.reachable(node(2)));
    assert_eq!(g.values_before(node(3), &BASE), Some(vec![1]));
    let mut cert = g.certificate();
    cert.check(&a, &Policy::default()).unwrap();
    assert_eq!(cert.states[node(1)][0].pending, Some(true));
    cert.states[node(1)][0].pending = Some(false);
    assert!(cert.check(&a, &Policy::default()).is_err());
}

#[test]
fn an_unknown_coprocessor_bit_cannot_annul_a_possible_store() {
    // BC1TL +2. Integer bindings supply no evidence about the FPU.
    let a = analyze(
        &[0x4503_0002, 0xad00_0000, 0, 0],
        &[(TEMP, 0x2000), (BASE, 1)],
    );
    let g = a.guarded();
    assert_eq!(g.branch_taken(0), None);
    let policy = Policy {
        writable: &[span(0x2004, 4)],
        ..Policy::default()
    };
    assert!(g.verify_memory(&policy).is_err());
    assert!(g.certificate().check(&a, &policy).is_err());
}
