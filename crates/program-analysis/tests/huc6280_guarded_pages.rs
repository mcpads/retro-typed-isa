//! Hudson HuC6280 hardware manual §§2.1–2.2 and software manual §4.
//! The oracle uses branch outcomes, page sizes and literal bus addresses.
//! It never queries register propagation or the unguarded page report
//! to decide which pairings are valid.
use huc6280::{
    AnalysisPoint, HuC6280, Instruction, RegisterLocation::StackPointer as S, TState, decode_bytes,
};
use program_analysis::{
    ByteSpan,
    memory::{
        CertificateError as C, GuardedPageCertificate, GuardedPageState, Image, ImageError,
        PageImageError as E, Policy, huc6280::PageMap,
    },
};

fn at(pc: u16) -> AnalysisPoint {
    AnalysisPoint::new(pc, TState::Clear)
}

fn map() -> PageMap {
    PageMap::new([
        None,
        Some(9),
        Some(3),
        Some(4),
        Some(5),
        Some(7),
        None,
        Some(7),
    ])
}

fn any() -> Policy<'static> {
    Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    }
}

fn byte(a: u32) -> ByteSpan {
    ByteSpan::new(a, 1).unwrap()
}

fn code(pc: u16, bytes: &[u8]) -> Vec<(u16, Instruction)> {
    let mut i = 0;
    let mut result = vec![];
    while i < bytes.len() {
        let op = decode_bytes(&bytes[i..]).unwrap();
        result.push((pc + i as u16, op));
        i += op.encoded_len();
    }
    result
}

// Both paths reach TII with nonzero, positive A. The incoming Z bit
// is gone. C and V cannot distinguish the two X/S/MPR combinations.
fn diamond(branch: u8) -> Vec<(u16, Instruction)> {
    code(
        0xe100,
        &[
            branch, 9, 0xa2, 0, 0x9a, 0xa9, 6, 0x53, 0x22, // X=S=0,   A=MPR1=MPR5=6
            0x80, 7, 0xa2, 0xff, 0x9a, 0xa9, 8, 0x53, 0x22, // X=S=$ff, A=MPR1=MPR5=8
            0x73, 0xff, 0x5f, 0xff, 0x9f, 3, 0, // TII $5fff,$9fff,3
            0xb0, 3, // BCS skip
            0x8d, 2, 0xa0, // STA $a002
            0xea,
        ],
    )
}

#[test]
fn whole_rows_survive_a_same_flag_join_and_only_real_stack_pairs_need_permission() {
    let mut input = diamond(0xd0); // BNE
    input.reverse();
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let bus = Policy {
        protected: &[byte(0x10100), byte(0xc1fd)],
        ..any()
    };
    // Product domains combine S=0 with bank 8 and S=$ff with bank 6.
    assert!(matches!(
        image.check_pages(at(0xe100), &[], map(), &any(), &bus),
        Err(E::Bus { .. })
    ));
    let solved = image
        .verify_guarded_pages(at(0xe100), &[], map(), &any(), &bus)
        .unwrap();
    let cert = solved.certificate();
    assert_eq!(
        image
            .check_guarded_pages(at(0xe100), &[], map(), &any(), &bus)
            .unwrap(),
        cert
    );
    image
        .check_guarded_page_certificate(at(0xe100), &[], map(), &any(), &bus, &cert)
        .unwrap();
    let block = (0..input.len())
        .find(|&i| solved.graph().input_index(i) == Some(3))
        .unwrap();
    let rows = &cert.states[block];
    assert_eq!(rows.len(), 8);
    for flags in 0..4 {
        for (s, bank) in [(0, 6), (0xff, 8)] {
            assert!(rows.contains(&GuardedPageState {
                flags,
                values: [
                    Some(bank),
                    Some(s),
                    None,
                    Some(s),
                    None,
                    Some(bank),
                    Some(3),
                    Some(4),
                    Some(5),
                    Some(bank),
                    None,
                    Some(7)
                ]
            }));
        }
    }
    let events = solved.accesses(block).unwrap();
    assert_eq!(events.len(), 24); // Two complete traces, independent of C/V.
    for (i, addr) in [
        (0, 0xc100),
        (2, 0xc1fe),
        (8, 0xc001),
        (12, 0x101ff),
        (14, 0x101fd),
        (20, 0x10001),
    ] {
        assert_eq!(events[i].bus, byte(addr));
    }
    assert!(solved.accesses(input.len()).is_none());
}

#[test]
fn carry_selects_the_bank_used_by_the_store_after_the_transfer() {
    let bus = Policy {
        protected: &[byte(0x10002)],
        ..any()
    };
    let run = |branch| {
        let code = diamond(branch);
        Image::<HuC6280>::new(&code)
            .prepare()?
            .verify_guarded_pages(at(0xe100), &[], map(), &any(), &bus)
    };
    // BCS installs bank 8 precisely when the later BCS skips the STA.
    let result = run(0xb0).unwrap();
    let store = (0..14)
        .find(|&i| result.graph().input_index(i) == Some(12))
        .unwrap();
    let stores = result.accesses(store).unwrap();
    assert_eq!(stores.len(), 1);
    assert_eq!(stores[0].bus, byte(0xc002));
    // BNE can select that same bank with C clear.
    assert!(matches!(
        run(0xd0),
        Err(E::Bus {
            input: 12,
            operand: 0,
            address: 0x10002,
            ..
        })
    ));
}

fn all_flags(values: [Option<u8>; 12]) -> Vec<GuardedPageState> {
    (0..16)
        .map(|flags| GuardedPageState { flags, values })
        .collect()
}

fn initial() -> [Option<u8>; 12] {
    [
        None,
        None,
        None,
        Some(0xff),
        None,
        Some(9),
        Some(3),
        Some(4),
        Some(5),
        Some(7),
        None,
        Some(7),
    ]
}

#[test]
fn hand_written_rows_require_whole_state_inclusion_and_every_offered_access() {
    // LDA #6; TAM #$20; STA $a001; NOP. At NOP forget every byte but
    // MPR7. Reverse the assignment order to avoid depending on a solver.
    let input = code(0xe100, &[0xa9, 6, 0x53, 0x20, 0x8d, 1, 0xa0, 0xea]);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let logical = Policy {
        protected: &[byte(0xe001)],
        ..any()
    };
    let check = |cert: &GuardedPageCertificate| {
        image.check_guarded_page_certificate(
            at(0xe100),
            &[(S, 0xff)],
            map(),
            &logical,
            &any(),
            cert,
        )
    };
    let mut loaded = initial();
    loaded[0] = Some(6);
    let mut mapped = loaded;
    mapped[9] = Some(6);
    let mut nop = [None; 12];
    nop[11] = Some(7);
    let after = |values| {
        (0..4)
            .rev()
            .map(|flags| GuardedPageState { flags, values })
            .collect()
    };
    let cert = GuardedPageCertificate {
        states: vec![
            all_flags(initial()),
            after(loaded),
            after(mapped),
            after(nop),
        ],
    };
    check(&cert).unwrap();

    let mut bad = cert.clone();
    bad.states[0].pop();
    assert!(matches!(check(&bad), Err(C::MissingEntry)));
    let mut bad = cert.clone();
    bad.states[0][0].values[1] = Some(0); // X is unconstrained at entry.
    assert!(matches!(check(&bad), Err(C::MissingEntry)));
    let mut bad = cert.clone();
    bad.states[2][0].values[9] = Some(7);
    assert!(matches!(
        check(&bad),
        Err(C::MissingSuccessor {
            input: 1,
            successor: 2
        })
    ));
    let mut bad = cert.clone();
    // The pair (S=$ff, MPR5=6) is absent even though both columns
    // contain the required byte for the correct NZCV assignment.
    let mut left = mapped;
    left[3] = Some(0);
    let mut right = mapped;
    right[9] = Some(7);
    bad.states[3] = after(left);
    bad.states[3].extend(after(right));
    assert!(matches!(
        check(&bad),
        Err(C::MissingSuccessor {
            input: 2,
            successor: 3
        })
    ));

    let mut bad = cert.clone();
    let mut extra = cert.states[2][0];
    extra.values[9] = Some(7);
    bad.states[2].push(extra);
    // All edges are covered, yet the extra STA can write the protected byte.
    assert!(matches!(
        check(&bad),
        Err(C::Obligation(E::Alias {
            input: 2,
            operand: 0,
            bus: 0xe001,
            ..
        }))
    ));
    let mut bad = cert.clone();
    bad.states[3][0].values[11] = None;
    assert!(matches!(
        check(&bad),
        Err(C::Obligation(E::Fetch {
            input: 3,
            address: 0xe107,
            actual: None,
            ..
        }))
    ));
}

#[test]
fn malformed_claims_and_duplicate_inputs_fail_before_widening_can_hide_them() {
    let input = code(0xe100, &[0xea]);
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let check = |cert: &GuardedPageCertificate| {
        image.check_guarded_page_certificate(at(0xe100), &[(S, 0xff)], map(), &any(), &any(), cert)
    };
    let mut cert = GuardedPageCertificate { states: vec![] };
    assert!(matches!(
        check(&cert),
        Err(C::PointCount {
            expected: 1,
            actual: 0
        })
    ));
    cert.states.push(all_flags(initial()));
    let mut row = cert.states[0][0];
    row.flags = 16;
    cert.states[0].push(row);
    assert!(matches!(
        check(&cert),
        Err(C::InvalidState {
            input: 0,
            state: 16
        })
    ));
    cert.states[0][16].flags = 0;
    assert!(matches!(
        check(&cert),
        Err(C::InvalidState {
            input: 0,
            state: 16
        })
    ));
    cert.states[0].pop();
    // More than 256 distinct rows for flags=0 are legitimate evidence.
    for n in 0..=256 {
        let mut extra = cert.states[0][0];
        extra.values[0] = Some(n as u8);
        extra.values[1] = Some((n / 256) as u8);
        cert.states[0].push(extra);
    }
    check(&cert).unwrap();
    let duplicated = [(S, 0xff), (S, 0xff)];
    assert!(matches!(
        image.check_guarded_page_certificate(at(0xe100), &duplicated, map(), &any(), &any(), &cert),
        Err(C::Obligation(E::Image(ImageError::Analysis(
            program_analysis::AnalysisError::Input(1)
        ))))
    ));
    assert!(matches!(
        image.check_guarded_pages(at(0xe100), &duplicated, map(), &any(), &any()),
        Err(E::Image(ImageError::Analysis(
            program_analysis::AnalysisError::Input(1)
        )))
    ));
}

#[test]
fn zero_displacement_retains_both_flag_origins_and_memory_bit_tests_keep_both_arms() {
    let input = code(0xe100, &[0x90, 0, 0xea]); // BCC +0, both outcomes lead to the NOP.
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let mut cert = image
        .check_guarded_pages(at(0xe100), &[(S, 0xff)], map(), &any(), &any())
        .unwrap();
    assert_eq!(cert.states[1], all_flags(initial()));
    for flags in [0, 2] {
        let row = cert.states[1].remove(flags);
        assert!(matches!(
            image.check_guarded_page_certificate(
                at(0xe100),
                &[(S, 0xff)],
                map(),
                &any(),
                &any(),
                &cert
            ),
            Err(C::MissingSuccessor {
                input: 0,
                successor: 1
            })
        ));
        cert.states[1].insert(flags, row);
    }
    for opcode in [0x0f, 0x8f] {
        // BBR0/BBS0 $10,+3
        let input = code(0xe100, &[opcode, 0x10, 3, 0x8d, 1, 0xa0, 0xea]);
        let image = Image::<HuC6280>::new(&input).prepare().unwrap();
        let result = image
            .verify_guarded_pages(at(0xe100), &[], map(), &any(), &any())
            .unwrap();
        assert_eq!(result.accesses(0).unwrap()[0].logical, byte(0x2010));
        let cert = result.certificate();
        assert!(cert.states.iter().all(|s| s.len() == 16));
        for &dest in result.graph().successors(0).unwrap() {
            let mut missing = cert.clone();
            missing.states[dest].clear();
            assert!(matches!(
                image.check_guarded_page_certificate(
                    at(0xe100),
                    &[],
                    map(),
                    &any(),
                    &any(),
                    &missing
                ),
                Err(C::MissingSuccessor { input: 0, .. })
            ));
        }
    }
}

#[test]
fn loop_widening_keeps_common_bytes_and_covers_each_back_edge() {
    // More than one X wrap is possible. INY executes only on wrap.
    // LDA #1 makes NZ independent of both counters at the loop head.
    let input = code(
        0xe100,
        &[
            0xa0, 0, 0xa2, 0, // LDY #0; LDX #0
            0xe8, 0xd0, 1, 0xc8, // INX; BNE +1; INY
            0xa9, 1, 0x80, 0xf8, // LDA #1; BRA $e104
        ],
    );
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let cert = image
        .check_guarded_pages(at(0xe100), &[(S, 0xff)], map(), &any(), &any())
        .unwrap();
    let mut common = initial();
    common[0] = Some(1);
    for flags in 0..4 {
        let head: Vec<_> = cert.states[2]
            .iter()
            .filter(|row| row.flags == flags)
            .collect();
        assert_eq!(head.len(), 1);
        assert_eq!(head[0].values, common);
    }
    image
        .check_guarded_page_certificate(at(0xe100), &[(S, 0xff)], map(), &any(), &any(), &cert)
        .unwrap();
    // Covering only the first pass through the loop is insufficient.
    let mut short = cert;
    short.states[2].retain(|row| row.flags & 4 != 0);
    assert!(matches!(
        image.check_guarded_page_certificate(
            at(0xe100),
            &[(S, 0xff)],
            map(),
            &any(),
            &any(),
            &short
        ),
        Err(C::MissingSuccessor {
            input: 6,
            successor: 2
        })
    ));
}

#[test]
fn stale_accumulator_is_overwritten_by_tma_and_unused_arms_are_still_checked_if_claimed() {
    let input = code(
        0xe100,
        &[
            0xa9, 6, 0x53, 0x22, // LDA #6; TAM #$22
            0xa9, 8, 0x43, 2, // LDA #8; TMA #2 reads MPR1
            0xc9, 6, 0xf0, 3, // CMP #6; BEQ skip
            0x8d, 1, 0xe0, // STA $e001
            0xea,
        ],
    );
    let logical = Policy {
        protected: &[byte(0xe001)],
        ..any()
    };
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let result = image
        .verify_guarded_pages(at(0xe100), &[], map(), &logical, &any())
        .unwrap();
    let check = |cert: &GuardedPageCertificate| {
        image.check_guarded_page_certificate(at(0xe100), &[], map(), &logical, &any(), cert)
    };
    let mut cert = result.certificate();
    check(&cert).unwrap();
    let index = |input| {
        (0..8)
            .find(|&i| result.graph().input_index(i) == Some(input))
            .unwrap()
    };
    assert!(cert.states[index(6)].is_empty());
    assert!(result.accesses(index(6)).unwrap().is_empty());
    let mut after = initial();
    after[0] = Some(6);
    after[3] = None;
    after[5] = Some(6);
    after[9] = Some(6);
    let expected = [6, 7].map(|flags| GuardedPageState {
        flags,
        values: after,
    });
    assert_eq!(cert.states[index(7)], expected);
    cert.states[index(6)].push(expected[0]);
    assert!(matches!(
        check(&cert),
        Err(C::Obligation(E::Image(ImageError::Memory(_))))
    ));
}

#[test]
fn sixteen_flag_assignments_share_a_single_full_transfer() {
    let input = code(0xe100, &[0xd3, 0, 0x80, 0, 0x40, 0, 0]); // TIN $8000,$4000,0
    let identity = PageMap::new([0, 1, 2, 3, 4, 5, 6, 7].map(Some));
    let image = Image::<HuC6280>::new(&input).prepare().unwrap();
    let result = image
        .verify_guarded_pages(at(0xe100), &[(S, 0xff)], identity, &any(), &any())
        .unwrap();
    let events = result.accesses(0).unwrap();
    assert_eq!(events.len(), 131_078);
    assert_eq!(events[131_073].logical, byte(0x7fff));
    assert_eq!(events[131_077].logical, byte(0x21ff));
    let mut cert = result.certificate();
    assert_eq!(cert.states[0].len(), 16);
    // The block has no successor. An extra S still needs all three
    // saves and pulls even if every seeded trace was authorized.
    let mut extra = cert.states[0][0];
    extra.values[3] = Some(0);
    cert.states[0].push(extra);
    let bus = Policy {
        protected: &[byte(0x2100)],
        ..any()
    };
    assert!(matches!(
        image.check_guarded_page_certificate(
            at(0xe100),
            &[(S, 0xff)],
            identity,
            &any(),
            &bus,
            &cert
        ),
        Err(C::Obligation(E::Bus {
            input: 0,
            operand: 0,
            address: 0x2100,
            ..
        }))
    ));
}
