//! Propose incoming HuC6280 cells from the input programs alone. List
//! instructions by descending address and claims in graph order.
use super::Rows;
use huc6280::{
    AnalysisPoint, HuC6280, Instruction,
    RegisterLocation::{Accumulator, StackPointer, X, Y},
    TState, decode_bytes,
};
use program_analysis::{
    ByteSpan,
    memory::{
        CertificateError, Image, ImageError, PageCertificate, PageCertificateError, PageClaim,
        PageImageError, Policy, Reason, Violation, huc6280::PageMap,
    },
};
use typed_isa_core::AccessKind::{Read, Write};

const BANKS: [u8; 8] = [0, 1, 3, 9, 7, 8, 6, 255];

fn inventory(family: u32, pc: u16) -> Vec<(u16, Instruction)> {
    let program: &[(u16, &[u8])] = match family {
        // BNE forks to the two LDA/TAM pairs. STA $402d,X joins them.
        0 => &[
            (0, &[0xd0, 6]),
            (2, &[0xa9, 4]),
            (4, &[0x53, 4]),
            (6, &[0x80, 4]),
            (8, &[0xa9, 255]),
            (10, &[0x53, 4]),
            (12, &[0x9d, 0x2d, 0x40]),
        ],
        // After TAM the backedge revisits the entry store with MPR2 = 4.
        1 => &[
            (0, &[0x8d, 0x2e, 0x40]),
            (3, &[0xa9, 4]),
            (5, &[0x53, 4]),
            (7, &[0xd0, 0xf7]),
            (9, &[0xea]),
        ],
        // TMA reads MPR7 and TAM copies A to both MPR2 and MPR3.
        2 => &[
            (0, &[0x43, 0x80]),
            (2, &[0x53, 0x0c]),
            (4, &[0x8d, 0x2e, 0x40]),
        ],
        // A data load leaves A unknown. Only family 4 replaces it before TAM.
        3 => &[
            (0, &[0xad, 0x2a, 0x20]),
            (3, &[0x53, 4]),
            (5, &[0x8d, 0x2e, 0x40]),
        ],
        4 => &[
            (0, &[0xad, 0x2a, 0x20]),
            (3, &[0xa9, 4]),
            (5, &[0x53, 4]),
            (7, &[0x8d, 0x2e, 0x40]),
        ],
        // The final operand byte at $a000 requires the original MPR5.
        5 | 6 => &[(0, &[0x53, 0x20]), (2, &[0xad, 0x2e, 0x40])],
        _ => unreachable!(),
    };
    program
        .iter()
        .rev()
        .map(|&(offset, bytes)| {
            let op = decode_bytes(bytes).unwrap();
            assert_eq!(op.encoded_len(), bytes.len());
            (pc + offset, op)
        })
        .collect()
}

fn arrivals(family: u32, a: u8) -> Vec<PageClaim> {
    let one = |n| Some(vec![n]);
    let entry = PageClaim {
        a: one(a),
        x: one(1),
        y: one(2),
        s: one(253),
        mpr: BANKS.map(one),
    };
    let row = |a, data| {
        let mut r = entry.clone();
        r.a = a;
        r.mpr[2] = data;
        r
    };
    match family {
        // Discovery offsets 0, 2, 8, 4, 10, 6, 12. The join must cover both arms.
        0 => vec![
            entry.clone(),
            entry.clone(),
            entry.clone(),
            row(one(4), one(3)),
            row(one(255), one(3)),
            row(one(4), one(4)),
            row(Some(vec![4, 255]), Some(vec![4, 255])),
        ],
        1 => {
            let head = row(Some(vec![4, 5]), Some(vec![3, 4]));
            let tail = row(one(4), one(4));
            vec![
                head.clone(),
                head,
                row(one(4), Some(vec![3, 4])),
                tail.clone(),
                tail,
            ]
        }
        2 => {
            let mut store = row(one(255), one(255));
            store.mpr[3] = one(255);
            vec![entry.clone(), row(one(255), one(3)), store]
        }
        3 => vec![entry.clone(), row(None, one(3)), row(None, None)],
        4 => vec![
            entry.clone(),
            row(None, one(3)),
            row(one(4), one(3)),
            row(one(4), one(4)),
        ],
        5 | 6 => {
            let mut load = entry.clone();
            load.mpr[5] = one(a);
            vec![entry, load]
        }
        _ => unreachable!(),
    }
}

fn propose(family: u32, change: u32, a: u8) -> PageCertificate {
    let mut states = arrivals(family, a);
    let last = states.len() - 1;
    match (family, change) {
        // The first eight proposals exercise the same obligations in each
        // program, including a harmless widening of the unused Y register.
        (_, 0) => {}
        (_, 1) => states[0].a = Some(vec![0]),
        (_, 2) => states[0].y = Some(vec![2, 2]),
        (_, 3) => states[0].y = Some(vec![2, 1]),
        (_, 4) => states[0].y = Some(vec![]),
        (_, 5) => {
            states.remove(0);
        }
        (_, 6) => states.push(states[0].clone()),
        (_, 7) => {
            for r in &mut states {
                r.y = None;
            }
        }
        // Narrow or widen the join. Banks 7 and 9 alias fixed bytes.
        (0, 8) => states[last].mpr[2] = Some(vec![4]),
        (0, 9) => states[last].mpr[2] = Some(vec![255]),
        (0, 10) => states[last].mpr[2] = Some(vec![4, 8, 255]),
        (0, 11) => states[last].mpr[2] = Some(vec![4, 7, 255]),
        (0, 12) => states[last].mpr[2] = Some(vec![4, 9, 255]),
        (0, 13) => states[last].mpr[2] = None,
        (0, 14) => states[last].a = Some(vec![4]),
        (0, 15) => states[last].x = Some(vec![1, 2]),
        // BNE has two internal edges. The immediate load on either
        // arm hides a bad incoming A from all later observations.
        (0, 16) => states[1].a = Some(vec![6]),
        (0, 17) => states[2].a = Some(vec![6]),
        // The loop head must include the seed and the backedge. A wider
        // MPR2 at the head must also survive up to the TAM.
        (1, 8) => states[0].a = Some(vec![5]),
        (1, 9) => states[0].mpr[2] = Some(vec![3]),
        (1, 10) => states[0].a = Some(vec![4]),
        (1, 11) => states[0].mpr[2] = Some(vec![4]),
        (1, 12..=14) => {
            for r in &mut states[..3] {
                r.mpr[2] = match change {
                    12 => Some(vec![3, 4, 8]),
                    13 => Some(vec![3, 4, 9]),
                    _ => None,
                };
            }
        }
        // STA preserves both incoming A values. Listing only 5 omits 4.
        (1, 15) => states[1].a = Some(vec![5]),
        // TMA supplies the accumulator. TAM writes both selected pages.
        (2, 8) => states[1].a = Some(vec![5]),
        (2, 9) => states[last].mpr[3] = Some(vec![9]),
        (2, 10) => states[last].mpr[2] = Some(vec![3]),
        (2, 11) => states[last].mpr[2] = Some(vec![8, 255]),
        (2, 12) => states[last].mpr[2] = Some(vec![9, 255]),
        (2, 13) => states[last].mpr[2] = None,
        (2, 14) => states[last].mpr[3] = None,
        (2, 15) => {
            states[1].a = Some(vec![8, 255]);
            states[last].a = Some(vec![8, 255]);
            states[last].mpr[2] = Some(vec![8, 255]);
            states[last].mpr[3] = Some(vec![8, 255]);
        }
        // An unsupported data value requires unknown even if the proposal
        // enumerates every possible byte.
        (3 | 4, 8) => states[1].a = Some((0..=255).collect()),
        (3 | 4, 9) => states[1].a = Some(vec![4]),
        (3 | 4, 10) => states[last].mpr[2] = Some(vec![3]),
        (3 | 4, 11) => states[last].mpr[2] = Some(vec![4, 8]),
        (3 | 4, 12) => states[last].mpr[2] = Some(vec![4, 9]),
        (3 | 4, 13) => {
            for r in &mut states[1..] {
                r.a = Some(vec![4]);
            }
            states[last].mpr[2] = Some(vec![4]);
        }
        (3 | 4, 14) => {
            for r in &mut states {
                r.a = None;
            }
        }
        (3 | 4, 15) => {
            for r in &mut states {
                r.mpr[7] = None;
            }
        }
        // Only the high byte of the load's operand depends on MPR5.
        (5 | 6, 8) => states[last].mpr[5] = Some(vec![if a == 8 { 6 } else { 8 }]),
        (5 | 6, 9) => states[last].mpr[5] = Some(vec![6, 8]),
        (5 | 6, 10) => states[last].mpr[5] = None,
        (5 | 6, 11) => states[last].mpr[2] = Some(vec![3, 8]),
        (5 | 6, 12) => states[last].mpr[2] = None,
        (5 | 6, 13) => states[last].mpr[4] = Some(vec![8]),
        (5 | 6, 14) => states[last].a = None,
        (5 | 6, 15) => states[last].x = None,
        _ => unreachable!(),
    }
    PageCertificate { states }
}

// Keep denials separate from failures to prepare the graph or inventory.
fn denied(error: PageImageError, probe: usize) {
    match error {
        PageImageError::Fetch {
            input: 0,
            address: 0xa000,
            expected: 0x10000,
            ..
        }
        | PageImageError::Missing {
            operand: 0,
            logical: 0x402e,
            ..
        }
        | PageImageError::Alias {
            operand: 0,
            address: 0x402e,
            bus: 0xe02e,
            alias: 0x802e,
            ..
        }
        | PageImageError::Alias {
            operand: 0,
            address: 0x402e,
            bus: 0x1202e,
            alias: 0x602e,
            ..
        } => {}
        PageImageError::Image(ImageError::Memory(Violation::Operand {
            operand: 0,
            kind: Write,
            reason: Reason::Outside { bytes },
            ..
        })) => assert_eq!((probe, bytes.first(), bytes.last()), (2, 0x402e, 0x402e)),
        PageImageError::Bus {
            operand: 0,
            address,
            kind,
            reason: Reason::Outside { bytes },
            ..
        } => {
            assert_eq!((bytes.first(), bytes.last()), (address, address));
            assert!(matches!(
                (probe, kind, address),
                (1, Write, 0x1fe02e) | (3, Read, 0x202a | 0x602e) | (4, Write, 0x1002e | 0x1fe02f)
            ));
        }
        _ => panic!("unexpected image denial on probe {probe}: {error:?}"),
    }
}

fn admission(
    result: Result<(), PageCertificateError>,
    family: u32,
    change: u32,
    count: usize,
    probe: usize,
) -> u32 {
    use CertificateError::*;
    // Missing edges take priority over failing data permissions. These
    // are original input positions in the reversed instruction inventory.
    let edge = match (family, change) {
        (0, 16) => Some((6, 5)),     // BNE fallthrough
        (0, 17) => Some((6, 2)),     // BNE taken
        (0, 8 | 14) => Some((1, 0)), // right TAM
        (0, 9) => Some((3, 0)),      // left BRA
        (1, 8 | 9) => Some((1, 4)),  // BNE back to entry
        (1, 15) => Some((4, 3)),     // STA to LDA on both visits
        (2, 8) | (3 | 4, 8 | 9 | 13) => Some((count - 1, count - 2)),
        (2, 9 | 10) | (3, 10..=12) | (4, 10 | 14) | (5 | 6, 8 | 13) => Some((1, 0)),
        _ => None,
    };
    let missing = match &result {
        Err(MissingSuccessor { input, successor }) => Some((*input, *successor)),
        _ => None,
    };
    assert_eq!(
        missing, edge,
        "family {family}, proposal {change}, probe {probe}"
    );
    match result {
        Ok(()) => return 1,
        Err(PointCount { expected, actual }) => {
            assert!(matches!(change, 5 | 6));
            assert_eq!(expected, count);
            assert_eq!(actual, if change == 5 { count - 1 } else { count + 1 });
        }
        Err(InvalidState { input, state }) => {
            assert!(matches!(change, 2..=4));
            assert_eq!((input, state), (count - 1, 2)); // entry Y
        }
        Err(MissingEntry) => assert!(change == 1 || (family == 1 && matches!(change, 10 | 11))),
        Err(MissingSuccessor { .. }) => {}
        Err(Obligation(error)) => {
            assert!(!matches!(change, 1..=6));
            denied(error, probe);
        }
    }
    0
}

fn grants(end: u32, holes: &[u32]) -> Vec<ByteSpan> {
    let mut first = 0;
    holes
        .iter()
        .copied()
        .chain([end])
        .map(|stop| {
            let span = ByteSpan::new(first, stop - first).unwrap();
            first = stop + 1;
            span
        })
        .collect()
}

pub(super) fn compare(rows: &mut Rows) {
    let logical = Policy {
        readable: &grants(1 << 16, &[]),
        writable: &grants(1 << 16, &[]),
        protected: &[ByteSpan::new(0x602e, 1).unwrap()],
    };
    let bus = Policy {
        readable: &grants(1 << 21, &[]),
        writable: &grants(1 << 21, &[]),
        protected: &[],
    };
    let probes = [
        (logical, bus),
        (
            logical,
            Policy {
                writable: &grants(1 << 21, &[0x1fe02e]),
                ..bus
            },
        ),
        (
            Policy {
                writable: &grants(1 << 16, &[0x402e]),
                ..logical
            },
            bus,
        ),
        (
            logical,
            Policy {
                readable: &grants(1 << 21, &[0x202a, 0x602e]),
                ..bus
            },
        ),
        (
            logical,
            Policy {
                writable: &grants(1 << 21, &[0x1002e, 0x1fe02f]),
                ..bus
            },
        ),
    ];
    let pages = PageMap::new(BANKS.map(Some));
    for family in 0..7 {
        let pc = if family < 5 { 0x8020 } else { 0x9ffc };
        let a = match family {
            5 => 8,
            6 => 6,
            _ => 5,
        };
        let entry = AnalysisPoint::new(pc, TState::Clear);
        let registers = [(Accumulator, a), (X, 1), (Y, 2), (StackPointer, 253)];
        let code = inventory(family, pc);
        let image = Image::<HuC6280>::new(&code).prepare().unwrap();
        let mut baseline = [0; 5];
        for (i, (l, b)) in probes.iter().enumerate() {
            match image.verify_pages(entry, &registers, pages, l, b) {
                Ok(_) => baseline[i] = 1,
                Err(e) => denied(e, i),
            }
        }
        let proposals = if family == 0 { 18 } else { 16 };
        for change in 0..proposals {
            let claim = propose(family, change, a);
            let mut actual = Vec::with_capacity(10);
            for (i, (l, b)) in probes.iter().enumerate() {
                let check = image.check_page_certificate(entry, &registers, pages, l, b, &claim);
                actual.push(baseline[i]);
                actual.push(admission(check, family, change, code.len(), i));
            }
            rows.check("page-certificate", &[family, change], actual);
        }
    }
}
