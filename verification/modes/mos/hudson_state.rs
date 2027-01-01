//! Hudson Software Manual Tables 2-3-1 through 2-3-3 and the
//! special addressing format 2. See also pce-devel's TAM/TMA notes.
//! T selects the ALU destination only for ADC, AND, EOR and ORA.
//! SBC has the same addressing forms but always uses A.
use huc6280::{
    AnalysisPoint as At, HuC6280, IndexRegister, Location as L, MemoryAddress as Addr,
    MemoryLocation, RegisterLocation as R, StatusLocation as P,
    TState::{self, *},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    ControlAction, StaticSemantics,
};

const INPUTS: [TState; 3] = [Clear, Set, Unknown];

#[test]
fn mapping_selectors() {
    use huc6280::{
        AddressingMode::Immediate,
        Instruction,
        Mnemonic::{Tam, Tma},
        Operand,
    };
    let mut wrong = [0; 3];
    for (op, name) in [(0x43, Tma), (0x53, Tam)] {
        for mask in 0..=255u8 {
            let i = Instruction::new(name, Immediate, Operand::Byte(mask)).unwrap();
            super::check::<HuC6280>(0x9000, &[op, mask], i);
            for state in INPUTS {
                let actual = HuC6280::semantics(&i, &At::new(0x9000, state));
                // Only the eight documented reads have a single specified
                // input. A write may select multiple MPRs. TAM #0 is idle.
                if op == 0x43 && mask.count_ones() != 1 {
                    wrong[0] += usize::from(actual.is_ok());
                    continue;
                }
                let f = actual.unwrap();
                let mut pages = 0u8;
                let mut accumulator = 0;
                for a in f.location_accesses {
                    assert_eq!(a.occurrence, Always);
                    match a.location {
                        L::Status(P::MemoryOperation) => assert_eq!(a.kind, Write),
                        L::Register(R::Accumulator) => {
                            assert_eq!(a.kind, if op == 0x43 { Write } else { Read });
                            accumulator += 1;
                        }
                        L::MemoryPageRegister(n) => {
                            assert_eq!(a.kind, if op == 0x43 { Read } else { Write });
                            assert!(n < 8);
                            pages |= 1 << n;
                        }
                        _ => panic!("unexpected mapping effect {a:?}"),
                    }
                }
                assert_eq!(f.control_flow.fallthrough, Some(At::new(0x9002, Clear)));
                wrong[1] += usize::from(pages != mask);
                wrong[2] += usize::from(accumulator != usize::from(mask != 0));
            }
        }
    }
    assert_eq!(wrong, [0; 3]);
}

#[test]
fn t_incoming_and_next() {
    let mut count = 0;
    let mut read_count = 0;
    for (op, row) in (0u8..=255).zip(super::hudson::MANUAL) {
        let Some((name, _)) = row else {
            continue;
        };
        // Hardware Manual H8-5, §2.1.5(6). Fetch clears T before
        // BRK or PHP can stack it. Use the printed mnemonic from the
        // software manual to identify the four consumers of incoming T.
        let consumes = matches!(name, "AND" | "ORA" | "EOR" | "ADC");
        for state in INPUTS {
            count += 1;
            let raw = [op, 0x80, 0x7e, 1, 2, 0, 0];
            let (_, f) = HuC6280::decode_with_semantics(&raw, &At::new(0xffff, state)).unwrap();
            let mut reads = false;
            let mut writes = false;
            for a in f.location_accesses {
                if a.location == L::Status(P::MemoryOperation) {
                    assert_eq!(a.occurrence, Always);
                    if a.kind == Read {
                        reads = true;
                    } else {
                        writes = true;
                    }
                }
            }
            assert_eq!(reads, consumes, "opcode {op:02X} {name} T={state:?}");
            read_count += usize::from(reads);
            assert!(writes, "opcode {op:02X}");
            let flow = f.control_flow;
            if let Some(next) = flow.fallthrough {
                assert_eq!(
                    next.t_state,
                    match op {
                        0xf4 => Set,
                        0x28 => Unknown,
                        _ => Clear,
                    }
                );
            } else {
                assert!(matches!(
                    op,
                    0 | 0x20 | 0x40 | 0x44 | 0x4c | 0x60 | 0x6c | 0x7c | 0x80
                ));
            }
            if let Some((target, _)) = flow.action.direct_transfer() {
                assert_eq!(target.t_state, Clear);
            }
            if let ControlAction::LinkedTransfer { return_site, .. } = flow.action {
                assert_eq!(return_site.t_state, Clear);
            }
        }
    }
    assert_eq!(count, 234 * 3);
    assert_eq!(read_count, 4 * 9 * 3);
}

#[test]
fn t_targets_across_addressing_modes() {
    let mem = L::Memory(MemoryLocation {
        address: Addr::ZeroPage {
            base: 0,
            index: Some(IndexRegister::X),
        },
        byte_len: 1,
    });
    for family in [0x00, 0x20, 0x40, 0x60, 0xe0] {
        for mode in [1, 5, 9, 13, 17, 18, 21, 25, 29] {
            let op = family | mode;
            let indexed = matches!(mode, 1 | 21 | 29);
            let word = matches!(mode, 13 | 25 | 29);
            for v in 0..=if word { 65535 } else { 255u16 } {
                let [lo, hi] = v.to_le_bytes();
                let raw = [op, lo, hi];
                for t in INPUTS {
                    let (_, facts) =
                        HuC6280::decode_with_semantics(&raw, &At::new(0xffff, t)).unwrap();
                    assert_eq!(
                        facts.control_flow.fallthrough,
                        Some(At::new(if word { 2 } else { 1 }, Clear))
                    );
                    let effective = if family == 0xe0 { Clear } else { t };
                    let mut wanted = Vec::new();
                    if effective != Set {
                        wanted.push(L::Register(R::Accumulator));
                    }
                    if effective != Clear {
                        wanted.push(mem);
                    }
                    let occurrence = if effective == Unknown {
                        Conditional
                    } else {
                        Always
                    };
                    for &dst in &wanted {
                        for k in [Read, Write] {
                            assert!(facts.location_accesses.iter().any(|a| a.location == dst
                                && a.kind == k
                                && a.occurrence == occurrence));
                        }
                    }
                    for a in &facts.location_accesses {
                        if a.kind == Write && !matches!(a.location, L::Status(_)) {
                            assert!(wanted.contains(&a.location));
                            assert_eq!(a.occurrence, occurrence);
                        }
                    }
                    let reads = |kind, occ| {
                        facts
                            .location_accesses
                            .iter()
                            .any(|a| a.location == kind && a.kind == Read && a.occurrence == occ)
                    };
                    assert_eq!(
                        reads(L::Register(R::X), Always),
                        indexed || effective == Set
                    );
                    assert_eq!(
                        reads(L::Register(R::Accumulator), Always),
                        effective == Clear
                    );
                    assert_eq!(
                        reads(L::Status(P::Decimal), Always),
                        family == 0x60 || family == 0xe0
                    );
                    assert_eq!(
                        reads(L::Status(P::Carry), Always),
                        family == 0x60 || family == 0xe0
                    );
                }
            }
        }
    }
}
