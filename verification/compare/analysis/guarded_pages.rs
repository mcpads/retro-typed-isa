//! HuC6280 branch and bank correlations. The proposal cases construct
//! arrivals directly from the two arms, without running a solver first.
use super::Rows;
use huc6280::{AnalysisPoint, HuC6280, Instruction, RegisterLocation, TState, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{
        CertificateError, GuardedPageCertificate as Certificate, GuardedPageState as State,
        GuardedPagedAnalysis as Report, Image, ImageError, PageImageError as Error, Policy,
        PreparedImage, Reason, Violation, huc6280::PageMap,
    },
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence,
};

const PC: u16 = 0xe100;
const REGS: &[(RegisterLocation, u8)] = &[(RegisterLocation::StackPointer, 0xff)];
const BANKS: [Option<u8>; 8] = [
    None,
    Some(9),
    Some(3),
    Some(4),
    Some(5),
    Some(7),
    None,
    Some(7),
];

fn placed(mut pc: u16, instructions: &[&[u8]]) -> Vec<(u16, Instruction)> {
    instructions
        .iter()
        .map(|bytes| {
            let op = decode_bytes(bytes).unwrap();
            assert_eq!(op.encoded_len(), bytes.len());
            let at = pc;
            pc += bytes.len() as u16;
            (at, op)
        })
        .collect()
}

fn split(op: u8, guard: u8) -> Vec<(u16, Instruction)> {
    // BCS or BNE selects (S=$00, bank 6) or (S=$ff, bank 8).
    // Both LDA immediates clear N and Z. Only BCS separates the
    // two outcomes by C at the final branch over STA $a002.
    placed(
        PC,
        &[
            &[guard, 9],
            &[0xa2, 0],
            &[0x9a],
            &[0xa9, 6],
            &[0x53, 0x22],
            &[0x80, 7],
            &[0xa2, 0xff],
            &[0x9a],
            &[0xa9, 8],
            &[0x53, 0x22],
            &[op, 0xff, 0x5f, 0xff, 0x9f, 3, 0],
            &[0xb0, 3],
            &[0x8d, 2, 0xa0],
            &[0xea],
        ],
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Probe {
    Grant,
    Logical(AccessKind, u32),
    Bus(AccessKind, u32),
}
use Probe::*;

impl Probe {
    fn apply<T>(self, f: impl FnOnce(&Policy<'_>, &Policy<'_>) -> T) -> T {
        let mut logical = Policy {
            readable: &[ByteSpan::new(0, 65536).unwrap()],
            writable: &[ByteSpan::new(0, 65536).unwrap()],
            protected: &[ByteSpan::new(0xe001, 1).unwrap()],
        };
        let mut bus = Policy {
            readable: &[ByteSpan::new(0, 1 << 21).unwrap()],
            writable: &[ByteSpan::new(0, 1 << 21).unwrap()],
            protected: &[],
        };
        let (policy, kind, address, last) = match self {
            Grant => return f(&logical, &bus),
            Logical(k, a) => (&mut logical, k, a, 0xffff),
            Bus(k, a) => (&mut bus, k, a, 0x1fffff),
        };
        let grants = [
            ByteSpan::new(0, address).unwrap(),
            ByteSpan::new(address + 1, last - address).unwrap(),
        ];
        match kind {
            Read => policy.readable = &grants,
            Write => policy.writable = &grants,
        }
        f(&logical, &bus)
    }

    fn denial(self, error: Error) {
        match error {
            Error::Bus {
                kind,
                address,
                reason: Reason::Outside { bytes },
                ..
            } => {
                assert_eq!(self, Bus(kind, address));
                assert_eq!(bytes, ByteSpan::new(address, 1).unwrap());
            }
            Error::Image(ImageError::Memory(Violation::Operand {
                kind,
                reason: Reason::Outside { bytes },
                ..
            })) => {
                assert_eq!(bytes.first(), bytes.last());
                assert_eq!(self, Logical(kind, bytes.first()));
            }
            // The high operand of LDA $402e is the first byte on page 5.
            Error::Fetch {
                input: 4,
                address: 0xa000,
                expected: 0xe000,
                actual: Some(0x10000),
            } => assert!(matches!(self, Grant | Bus(Read, 0x602e))),
            e => panic!("unexpected guarded failure under {self:?}: {e:?}"),
        }
    }
}

fn verify(image: &PreparedImage<'_, HuC6280>, pc: u16, probe: Probe) -> Option<Report> {
    let at = AnalysisPoint::new(pc, TState::Clear);
    let map = PageMap::new(BANKS);
    probe.apply(|l, b| {
        let report = image.verify_guarded_pages(at, REGS, map, l, b);
        let compact = image.check_guarded_pages(at, REGS, map, l, b);
        match report {
            Ok(proof) => {
                let certificate = proof.certificate();
                assert_eq!(certificate, compact.unwrap());
                image
                    .check_guarded_page_certificate(at, REGS, map, l, b, &certificate)
                    .unwrap();
                Some(proof)
            }
            Err(error) => {
                probe.denial(error);
                probe.denial(compact.unwrap_err());
                None
            }
        }
    })
}

// Lean uses placement order. Public certificate rows use graph order.
fn indices<const N: usize>(report: &Report) -> [usize; N] {
    let graph = report.graph();
    assert_eq!(graph.facts().instructions().len(), N);
    let mut indices = [usize::MAX; N];
    for i in 0..N {
        let input = graph.input_index(i).unwrap();
        assert_eq!(indices[input], usize::MAX);
        indices[input] = i;
    }
    indices
}

fn observations(proof: &Report, out: &mut Vec<u32>) {
    let graph = indices::<14>(proof);
    let cert = proof.certificate();
    assert_eq!(cert.states.len(), graph.len());
    for (input, &i) in graph.iter().enumerate() {
        let states = &cert.states[i];
        assert!(states.iter().map(|s| (s.flags, s.values)).is_sorted());
        out.push(states.len() as u32);
        for s in states {
            out.push(s.flags.into());
            out.extend(s.values.map(|v| v.map_or(256, u32::from)));
        }
        if !matches!(input, 10 | 12) {
            assert!(proof.accesses(i).unwrap().is_empty());
        }
    }
    for input in [10, 12] {
        let accesses = proof.accesses(graph[input]).unwrap();
        if input == 10 {
            // Lexicographic values put A=6 before A=8. Each distinct
            // tuple contributes a complete trace in its own event order.
            assert_eq!(accesses.len(), 24);
            assert_eq!(accesses[0].logical.first(), 0x2100);
            assert_eq!(accesses[12].logical.first(), 0x21ff);
            assert!(
                accesses
                    .iter()
                    .enumerate()
                    .all(|(i, a)| a.operand == i % 12)
            );
        } else {
            assert!(accesses.iter().map(|a| a.bus.first()).is_sorted());
        }
        let mut events = Vec::new();
        for a in accesses {
            assert_eq!(a.logical.first(), a.logical.last());
            assert_eq!(a.bus.first(), a.bus.last());
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            events.push([
                a.operand as u32,
                a.logical.first(),
                a.bus.first(),
                u32::from(a.kind == Write),
            ]);
        }
        events.sort_unstable();
        out.push(events.len() as u32);
        out.extend(events.into_iter().flatten());
    }
}

fn transfer(op: u8, guard: u8) -> Vec<u32> {
    let code = split(op, guard);
    let image = Image::<HuC6280>::new(&code).prepare().unwrap();
    let proof = verify(&image, PC, Grant).unwrap();
    let mut out = vec![1];
    for probe in [
        Bus(Write, 0x10100),
        Bus(Read, 0xc1fd),
        Bus(Write, 0xc100),
        Bus(Read, 0x101fd),
        Bus(Write, 0x10001),
        Bus(Read, 0x8001),
        Logical(Write, 0xa001),
        Bus(Write, 0x10002),
        Bus(Write, 0xc002),
        Bus(Read, 0x101ff),
    ] {
        if matches!(probe, Bus(Write, 0x10100) | Bus(Read, 0xc1fd)) {
            // Independent S and MPR1 domains would require both
            // impossible pairs. Exercise that public control as well.
            probe.apply(|l, b| {
                let at = AnalysisPoint::new(PC, TState::Clear);
                let product = image.check_pages(at, REGS, PageMap::new(BANKS), l, b);
                probe.denial(product.expect_err("the product admits crossed pairs"));
            });
        }
        out.push(u32::from(verify(&image, PC, probe).is_some()));
    }
    observations(&proof, &mut out);
    out
}

// Build every row from the program text. N, Z, C and V occupy bits
// 3..0. Each arm after LDX is independent of the incoming N and Z.
fn propose(guard: u8, change: u32) -> Certificate {
    let mut rows: [Vec<State>; 14] = std::array::from_fn(|_| Vec::new());
    let mut values = [None; 12];
    values[3] = Some(0xff);
    values[4..].copy_from_slice(&BANKS);
    for flags in 0..16 {
        let entry = State { flags, values };
        let taken = match guard {
            0xb0 => flags & 2 != 0, // BCS
            0xd0 => flags & 4 == 0, // BNE
            _ => unreachable!(),
        };
        rows[0].push(entry);
        rows[if taken { 6 } else { 1 }].push(entry);
    }
    // Preserve first arrival in increasing entry flag order. At flags
    // zero BNE takes the second arm while BCS falls through.
    let mut arms = [(1, 0, 6, 4), (6, 0xff, 8, 8)];
    if guard == 0xd0 {
        arms.reverse();
    }
    for (offset, x, bank, nz) in arms {
        for cv in 0..4 {
            if guard == 0xb0 && (cv & 2 != 0) != (offset == 6) {
                continue;
            }
            let mut s = State {
                flags: nz | cv,
                values,
            };
            s.values[1] = Some(x);
            rows[offset + 1].push(s); // TXS
            s.values[3] = Some(x);
            rows[offset + 2].push(s); // LDA
            s.values[0] = Some(bank);
            s.flags = cv;
            rows[offset + 3].push(s); // TAM
            s.values[5] = Some(bank);
            s.values[9] = Some(bank);
            if offset == 1 {
                rows[5].push(s); // BRA
            }
            rows[10].push(s);
            // Pulls read memory. No value guarantee about saved cells.
            s.values[..3].fill(None);
            rows[11].push(s);
            if cv & 2 == 0 {
                rows[12].push(s);
            }
            rows[13].push(s);
        }
    }
    match change {
        0 => {}
        1 => rows[0].retain(|s| s.flags != 15),
        2 => rows[10].retain(|s| s.values[3] != Some(0)),
        3 => rows[11].retain(|s| s.values[3] != Some(0xff)),
        4 => rows[10].iter_mut().for_each(|s| s.values[1] = None),
        5 => rows[10].iter_mut().for_each(|s| s.values[3] = None),
        6 | 7 => {
            let mut s = rows[10][0];
            if change == 7 {
                s.flags = 16;
            }
            rows[10].push(s);
        }
        // Adding crossed pairs can require more permissions. Replacing
        // the originals loses real arrivals even if every column of a
        // BNE row still appears somewhere under the requested flags.
        8 | 12 => {
            for row in &mut rows[10..] {
                let original = row.clone();
                if change == 12 {
                    row.clear();
                }
                for mut state in original {
                    state.values[3] = state.values[3].map(|s| !s);
                    row.push(state);
                }
            }
        }
        9 => rows.iter_mut().for_each(|r| r.reverse()),
        10 => rows[12].clear(),
        11 => rows[13].iter_mut().for_each(|s| s.values[3] = None),
        _ => unreachable!(),
    }
    // Structural discovery visits fallthrough before the taken edge.
    let order = [0, 1, 6, 2, 7, 3, 8, 4, 9, 5, 10, 11, 12, 13];
    Certificate {
        states: order.map(|i| std::mem::take(&mut rows[i])).into(),
    }
}

fn claim(guard: u8, change: u32) -> [u32; 2] {
    use CertificateError::{InvalidState, MissingEntry, MissingSuccessor, Obligation};
    let code = split(0x73, guard);
    let image = Image::<HuC6280>::new(&code).prepare().unwrap();
    let at = AnalysisPoint::new(PC, TState::Clear);
    let claim = propose(guard, change);
    [Grant, Bus(Write, 0x10100)].map(|probe| {
        probe.apply(|l, b| {
            let result =
                image.check_guarded_page_certificate(at, REGS, PageMap::new(BANKS), l, b, &claim);
            let Err(error) = result else { return 1 };
            match (change, error) {
                (6 | 7, InvalidState { input: 10, .. }) | (1, MissingEntry) => {}
                (_, MissingSuccessor { input, successor }) => {
                    assert!(matches!(
                        (change, input, successor),
                        (2, 5, 10) | (3 | 5, 10, 11) | (10, 11, 12) | (12, 5 | 9, 10)
                    ));
                }
                (5, Obligation(Error::Image(ImageError::Memory(_)))) => {}
                // Crossed pairs in change 12 can also fail the bus policy.
                (8 | 12, Obligation(e)) => {
                    probe.denial(e);
                }
                (_, e) => panic!("unexpected claim failure for {guard:#x}, change {change}: {e:?}"),
            }
            0
        })
    })
}

fn fetch(guard: u8, imm: u8, bank: u8) -> Vec<u32> {
    let pc = 0x9ff6;
    let code = placed(
        pc,
        &[
            &[0xa9, imm],
            &[guard, 4],
            &[0xa9, bank],
            &[0x53, 0x20],
            &[0xad, 0x2e, 0x40],
        ],
    );
    let image = Image::<HuC6280>::new(&code).prepare().unwrap();
    let proof = verify(&image, pc, Grant);
    let denied = verify(&image, pc, Bus(Read, 0x602e));
    let mut out = vec![u32::from(proof.is_some()), u32::from(denied.is_some())];
    let counts = proof.map_or([0; 5], |p| {
        let cert = p.certificate();
        indices::<5>(&p).map(|i| cert.states[i].len() as u32)
    });
    out.extend(counts);
    out
}

fn t_state(x: u8, imm: u8, setup: u8) -> [u32; 5] {
    // BEQ skips the prefix and ORA. Only SET changes the ORA
    // destination from A to the direct-page byte selected by X.
    let code = placed(
        PC,
        &[
            &[0xa2, x],
            &[0xa9, imm],
            &[0xf0, 3],
            &[setup],
            &[0x09, 1],
            &[0xea],
        ],
    );
    let image = Image::<HuC6280>::new(&code).prepare().unwrap();
    let logical = 0x2000 + u32::from(x);
    let bus = 0x12000 + u32::from(x);
    [
        Grant,
        Logical(Read, logical),
        Logical(Write, logical),
        Bus(Read, bus),
        Bus(Write, bus),
    ]
    .map(|p| {
        let Some(proof) = verify(&image, PC, p) else {
            return 0;
        };
        let ora = indices::<6>(&proof)[4];
        let accesses = proof.accesses(ora).unwrap();
        if setup == 0xf4 && imm != 0 {
            assert_eq!(accesses.len(), 2);
            for (a, kind) in accesses.iter().zip([Read, Write]) {
                assert_eq!(a.kind, kind);
                assert_eq!(a.logical, ByteSpan::new(logical, 1).unwrap());
                assert_eq!(a.bus, ByteSpan::new(bus, 1).unwrap());
            }
        } else {
            assert!(accesses.is_empty());
        }
        1
    })
}

pub(super) fn compare(rows: &mut Rows) {
    for op in [0x73, 0xc3, 0xd3, 0xe3, 0xf3] {
        for guard in [0xb0, 0xd0] {
            rows.check(
                "guarded-page",
                &[op.into(), guard.into()],
                transfer(op, guard),
            );
        }
    }
    for guard in [0xb0, 0xd0] {
        for change in 0..=12 {
            rows.check(
                "guarded-page-claim",
                &[guard.into(), change],
                claim(guard, change),
            );
        }
    }
    for guard in [0xf0, 0xd0] {
        for imm in [0, 1] {
            for bank in [7, 8] {
                rows.check(
                    "guarded-page-fetch",
                    &[guard.into(), imm.into(), bank.into()],
                    fetch(guard, imm, bank),
                );
            }
        }
    }
    for x in [0, 255] {
        for imm in [0, 1] {
            for setup in [0xf4, 0xea] {
                rows.check(
                    "guarded-page-t",
                    &[x.into(), imm.into(), setup.into()],
                    t_state(x, imm, setup),
                );
            }
        }
    }
}
