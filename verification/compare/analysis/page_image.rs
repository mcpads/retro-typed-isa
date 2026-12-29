//! Placed HuC6280 branches change the mapping of data and instruction
//! bytes independently. Compare the resulting bus identities against
//! the supplied entry image, including fetches across a page boundary.
use super::Rows;
use huc6280::{AnalysisPoint, HuC6280, Instruction, TState, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{
        Image, ImageError, ImagePart, PageImageError as Error, PagedAnalysis, Policy, Reason,
        StorageError, StorageTarget, Violation, huc6280::PageMap,
    },
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence,
};

const DATA: u32 = 0x402e;

fn pages(data: Option<u8>) -> PageMap {
    PageMap::new([
        Some(0),
        Some(1),
        data,
        Some(9),
        Some(7),
        Some(8),
        Some(6),
        Some(255),
    ])
}

fn byte(address: u32) -> ByteSpan {
    ByteSpan::new(address, 1).unwrap()
}

// The final LDA or STA is first in the inventory and last on every path.
fn accesses(proof: &PagedAnalysis, kind: AccessKind) -> Vec<u32> {
    let g = proof.ordinary().graph();
    let mut bytes = Vec::new();
    for i in 0..g.facts().instructions().len() {
        let ops = proof.accesses(i).unwrap();
        if g.input_index(i) != Some(0) {
            assert!(ops.is_empty());
            continue;
        }
        for a in ops {
            assert_eq!(a.operand, 0);
            assert_eq!(a.kind, kind);
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            assert_eq!(a.logical, byte(DATA));
            assert_eq!(a.bus.first(), a.bus.last());
            bytes.push(a.bus.first());
        }
    }
    assert!(!bytes.is_empty());
    bytes.sort_unstable();
    bytes.dedup();
    bytes
}

fn denied(kind: AccessKind, bytes: ByteSpan, policy: Policy<'_>) {
    let grants = match kind {
        Read => policy.readable,
        Write => policy.writable,
    };
    assert!(
        grants
            .iter()
            .all(|p| bytes.last() < p.first() || p.last() < bytes.first())
    );
}

fn only(mut policy: Policy<'_>, kind: AccessKind) -> Policy<'_> {
    match kind {
        Read => policy.writable = &[],
        Write => policy.readable = &[],
    }
    policy
}

fn branches(pc: u16, op: u8, x: u8, y: u8, left: u8, right: u8) -> [(u16, Instruction); 7] {
    [
        (pc + 12, decode_bytes(&[op, 0x2e, 0x40]).unwrap()),
        (pc + 10, decode_bytes(&[0x53, right]).unwrap()), // TAM
        (pc + 8, decode_bytes(&[0xa9, y]).unwrap()),      // LDA #y
        (pc + 6, decode_bytes(&[0x80, 4]).unwrap()),      // BRA to access
        (pc + 4, decode_bytes(&[0x53, left]).unwrap()),
        (pc + 2, decode_bytes(&[0xa9, x]).unwrap()),
        (pc, decode_bytes(&[0xd0, 6]).unwrap()), // BNE to LDA #y
    ]
}

fn join(op: u8, x: u8, y: u8, variant: u32) -> Vec<u32> {
    let (left, right, entry) = match variant {
        0 => (4, 4, None),
        1 => (12, 12, None), // Both arms also remap the protected page.
        2 => (0, 4, Some(3)),
        3 if matches!(y, 7 | 9) => (0, 0, None),
        3 => (0, 4, None),
        _ => unreachable!(),
    };
    let code = branches(0x8020, op, x, y, left, right);
    let prepared = Image::<HuC6280>::new(&code).prepare().unwrap();
    let at = AnalysisPoint::new(0x8020, TState::Clear);
    let map = pages(entry);
    let kind = if op == 0x8d { Write } else { Read };
    // Either arm can witness a denial. Its address must name an
    // actual candidate, even if both arms fail for different reasons.
    let candidates = [
        if left == 0 { entry } else { Some(x) },
        if right == 0 { entry } else { Some(y) },
    ]
    .map(|bank| bank.map(|n| u32::from(n) * 8192 + 0x2e));
    let logical = Policy {
        readable: &[ByteSpan::new(0, 65536).unwrap()],
        writable: &[ByteSpan::new(0, 65536).unwrap()],
        protected: &[byte(0x602e)],
    };
    let bus = Policy {
        readable: &[ByteSpan::new(0, 1 << 21).unwrap()],
        writable: &[ByteSpan::new(0, 1 << 21).unwrap()],
        protected: &[],
    };
    let check = |l: Policy<'_>, b: Policy<'_>| {
        match prepared.verify_pages(at, &[], map, &l, &b) {
            Ok(proof) => (0, accesses(&proof, kind)),
            Err(Error::Missing {
                input: 0,
                operand: 0,
                logical: DATA,
            }) => {
                assert!(candidates.contains(&None));
                (2, vec![])
            }
            Err(Error::Alias {
                input: 0,
                operand: 0,
                address: DATA,
                bus,
                alias,
                target,
            }) => {
                assert_eq!(kind, Write);
                assert!(candidates.contains(&Some(bus)));
                // The last byte of the instruction and the reserved
                // singleton belong to their original pages even after TAM.
                assert!(matches!(
                    (bus, alias, target),
                    (
                        0xe02e,
                        0x802e,
                        StorageTarget::Image(ImagePart::Instruction(0))
                    ) | (0x1202e, 0x602e, StorageTarget::Protected(0))
                ));
                (3, vec![])
            }
            Err(Error::Image(ImageError::Memory(Violation::Operand {
                input: 0,
                operand: 0,
                kind: actual,
                reason: Reason::Outside { bytes },
            }))) => {
                assert_eq!(actual, kind);
                assert_eq!(bytes, byte(DATA));
                denied(kind, bytes, l);
                (4, vec![])
            }
            Err(Error::Bus {
                input: 0,
                operand: 0,
                logical: DATA,
                address,
                kind: actual,
                reason: Reason::Outside { bytes },
            }) => {
                assert_eq!(actual, kind);
                assert!(candidates.contains(&Some(address)));
                assert_eq!(bytes, byte(address));
                denied(kind, bytes, b);
                (5, vec![])
            }
            Err(e) => panic!("unexpected join failure: {e:?}"),
        }
    };
    let (outcome, bytes) = check(logical, bus);
    let mut result = vec![bytes.len() as u32];
    result.extend_from_slice(&bytes);
    result.push(outcome);
    let mut probe = |l: Policy<'_>, b: Policy<'_>| {
        let (class, observed) = check(l, b);
        if class == 0 {
            assert_eq!(observed, bytes);
        }
        result.push(u32::from(class == 0));
    };
    probe(only(logical, Read), bus);
    probe(only(logical, Write), bus);
    probe(logical, only(bus, Read));
    probe(logical, only(bus, Write));
    // Neither arm chooses bank 8. The last probe must leave the
    // baseline unchanged even if the entry map initially lacks MPR2.
    for hole in [0x802e, 0x1fe02e, 0x602e, 0x1002e] {
        let grants = [
            ByteSpan::new(0, hole).unwrap(),
            ByteSpan::new(hole + 1, 0x1fffff - hole).unwrap(),
        ];
        probe(
            logical,
            Policy {
                readable: &grants,
                writable: &grants,
                protected: &[],
            },
        );
    }
    result
}

fn fetch(mask: u8, a: Option<u8>) -> u32 {
    // Last byte of LDA $402E is on the next logical page. An unknown
    // accumulator uses two NOPs to leave the TAM and LDA addresses fixed.
    let mut code = vec![
        (0x9ffe, decode_bytes(&[0xad, 0x2e, 0x40]).unwrap()),
        (0x9ffc, decode_bytes(&[0x53, mask]).unwrap()),
    ];
    if let Some(n) = a {
        code.push((0x9ffa, decode_bytes(&[0xa9, n]).unwrap()));
    } else {
        for pc in [0x9ffb, 0x9ffa] {
            code.push((pc, decode_bytes(&[0xea]).unwrap()));
        }
    }
    let prepared = Image::<HuC6280>::new(&code).prepare().unwrap();
    let at = AnalysisPoint::new(0x9ffa, TState::Clear);
    let grant = Policy {
        readable: &[ByteSpan::ALL],
        ..Policy::default()
    };
    let map = pages(Some(3));
    // A fixed storage map carries no proof of TAM's accumulator.
    match prepared.map_storage(&map.windows(23), &grant) {
        Ok(_) => assert_eq!(mask, 0),
        Err(StorageError::MappingChange(1)) => assert_ne!(mask, 0),
        Err(e) => panic!("unexpected fixed storage failure: {e:?}"),
    }
    match prepared.verify_pages(at, &[], map, &grant, &grant) {
        Ok(proof) => {
            assert_eq!(accesses(&proof, Read), [0x602e]);
            0
        }
        Err(Error::Fetch {
            input: 0,
            address,
            expected,
            actual,
        }) => {
            let (first, anchor, offset) = if mask & 0x10 != 0 && a != Some(7) {
                (0x9ffe, 0xfffe, 0x1ffe)
            } else {
                assert!(mask & 0x20 != 0 && a != Some(8));
                (0xa000, 0x10000, 0)
            };
            assert_eq!((address, expected), (first, anchor));
            assert_eq!(actual, a.map(|n| u32::from(n) * 8192 + offset));
            1
        }
        Err(e) => panic!("unexpected fetch failure: {e:?}"),
    }
}

// At $9FFE the opcode and low operand are fixed on both arms.
// The high operand must keep its original identity on both as well.
fn fetch_join(x: u8, y: u8) -> u32 {
    let code = branches(0x9ff2, 0xad, x, y, 0x20, 0x20);
    let prepared = Image::<HuC6280>::new(&code).prepare().unwrap();
    let at = AnalysisPoint::new(0x9ff2, TState::Clear);
    let grant = Policy {
        readable: &[ByteSpan::ALL],
        ..Policy::default()
    };
    match prepared.verify_pages(at, &[], pages(Some(3)), &grant, &grant) {
        Ok(proof) => {
            assert_eq!(accesses(&proof, Read), [0x602e]);
            0
        }
        Err(Error::Fetch {
            input: 0,
            address: 0xa000,
            expected: 0x10000,
            actual: Some(a),
        }) => {
            assert_ne!(a, 0x10000);
            assert!([x, y].map(|b| u32::from(b) * 8192).contains(&a));
            1
        }
        Err(e) => panic!("unexpected joined fetch failure: {e:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for op in [0x8d, 0xad] {
        for (x, y) in [(4, 255), (255, 4), (4, 4), (4, 7), (4, 9), (7, 9)] {
            for variant in 0..4 {
                rows.check(
                    "page-join",
                    &[op.into(), x.into(), y.into(), variant],
                    join(op, x, y, variant),
                );
            }
        }
    }
    for mask in [0, 0x10, 0x20, 0x30] {
        for a in [Some(7), Some(8), Some(255), None] {
            rows.check(
                "page-fetch",
                &[mask.into(), a.map_or(256, u32::from)],
                [fetch(mask, a)],
            );
        }
    }
    for (x, y) in [(8, 9), (9, 8), (7, 8), (8, 7), (8, 8), (255, 255)] {
        rows.check("page-fetch-join", &[x.into(), y.into()], [fetch_join(x, y)]);
    }
}
