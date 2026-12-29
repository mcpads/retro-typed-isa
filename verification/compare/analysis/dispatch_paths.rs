//! Close a PSX table jump through its own slot and each JR ra slot.
//! Keep row order, the deduplicated edge set and register demand distinct.
use super::Rows;
use program_analysis::{
    ByteSpan,
    dispatch::{PsxPathContract, PsxPathError, PsxPaths, PsxTable},
    memory::{Policy, StorageWindow},
};
use psx_r3000a::{Instruction, Register as R, decode_word};

const TABLE: u32 = 0x100;
const OUTPUT: u32 = 0x200;
const DEFAULT: u32 = 128;
const DESTINATIONS: [&[u32]; 3] = [&[64, 96], &[64, 64], &[64, 96, 64]];
const PCS: [u32; 16] = [
    0, 4, 8, 12, 16, 20, 24, 64, 68, 72, 96, 100, 104, 128, 132, 136,
];

const JR_RA: u32 = 0x03e0_0008;
const STORE: u32 = 0xac0a_0200; // SW t2,0x200(zero)
const LOAD: u32 = 0x8c0a_0100; // LW t2,0x100(zero)
const SET: u32 = 0x340a_0001; // ORI t2,zero,1
// No access, read, write, read before write (ADDU t2,t2,zero).
const OPS: [u32; 4] = [0, STORE, SET, 0x0140_5021];

type Code = Vec<(u32, Instruction)>;

fn placed(start: u32, words: &[u32]) -> Code {
    words
        .iter()
        .enumerate()
        .map(|(i, &word)| {
            let pc = start + 4 * i as u32;
            (pc, decode_word(word, pc).unwrap())
        })
        .collect()
}

fn bytes(destinations: &[u32]) -> Vec<u8> {
    destinations
        .iter()
        .flat_map(|pc| pc.to_le_bytes())
        .collect()
}

struct Example {
    prefix: Code,
    tails: Code,
    expected: &'static [u32],
    bytes: Vec<u8>,
}

impl Example {
    fn new(layout: usize, ops: [u32; 3], slot: u32) -> Self {
        let expected = DESTINATIONS[layout];
        let prefix = placed(
            0,
            &[
                0x2c88_0000 | expected.len() as u32, // SLTIU t0,a0,count
                0x1100_001e,                         // BEQ t0,zero,128
                0x0004_4080,                         // SLL t0,a0,2
                0x8d09_0100,                         // LW t1,0x100(t0)
                0,                                   // load delay
                0x0120_0008,                         // JR t1
                slot,
            ],
        );
        let mut tails = Vec::new();
        for (pc, op) in [64, 96, DEFAULT].into_iter().zip(ops) {
            if pc != 96 || layout != 1 {
                tails.extend(placed(pc, &[op, JR_RA, 0]));
            }
        }
        Self {
            prefix,
            tails,
            expected,
            bytes: bytes(expected),
        }
    }

    fn replace(&mut self, pc: u32, word: u32) {
        let (_, instruction) = self
            .prefix
            .iter_mut()
            .chain(&mut self.tails)
            .find(|(at, _)| *at == pc)
            .unwrap();
        *instruction = decode_word(word, pc).unwrap();
    }

    fn table(&self) -> PsxTable<'_> {
        PsxTable {
            code: &self.prefix,
            base: TABLE,
            bytes: &self.bytes,
            expected: self.expected,
            fallback: DEFAULT,
        }
    }
}

fn mask(domain: &[u32], pcs: impl IntoIterator<Item = u32>) -> u32 {
    let mut bits = 0;
    for pc in pcs {
        let bit = domain
            .iter()
            .position(|&p| p == pc)
            .unwrap_or_else(|| panic!("unexpected PC {pc:#x} in {domain:x?}"));
        bits |= 1 << bit;
    }
    bits
}

fn graph(paths: &PsxPaths, layout: usize) {
    let dispatch = paths.dispatch();
    let expected = DESTINATIONS[layout];
    assert_eq!(dispatch.selector(), R::A0);
    assert_eq!(dispatch.jump(), 20);
    assert_eq!(dispatch.cases(), expected);
    assert_eq!(dispatch.fallback(), DEFAULT);
    for (n, &pc) in expected.iter().enumerate() {
        assert_eq!(dispatch.destination(n as u32), pc);
    }
    for outside in [expected.len() as u32, 0x8000_0000, u32::MAX] {
        assert_eq!(dispatch.destination(outside), DEFAULT);
    }
    for pc in [0, 4, 12, 16, 20] {
        assert_eq!(paths.successors(pc).unwrap(), [pc + 4]);
    }
    for pc in [8, 24] {
        assert!(
            paths
                .successors(pc)
                .unwrap()
                .windows(2)
                .all(|w| w[0] < w[1])
        );
    }
    for pc in [64, 96, DEFAULT] {
        if pc == 96 && layout == 1 {
            for absent in [pc, pc + 4, pc + 8] {
                assert_eq!(paths.successors(absent), None);
            }
        } else {
            assert_eq!(paths.successors(pc).unwrap(), [pc + 4]);
            assert_eq!(paths.successors(pc + 4).unwrap(), [pc + 8]);
            assert!(paths.successors(pc + 8).unwrap().is_empty());
        }
    }
    assert_eq!(paths.successors(TABLE), None);
    // SLTIU and the branch slot both read the selector. The flag is
    // replaced in that slot before it is used as the table index.
    assert_eq!(paths.live_in(R::A0, false), [0, 4, 8].into());
    assert_eq!(paths.live_in(R::T0, false), [4, 12].into());
}

fn observe(paths: &PsxPaths, live_out: bool) -> [u32; 11] {
    let fallback = paths.successors(8).unwrap();
    let targets = paths.successors(24).unwrap();
    let live = paths.live_in(R::T2, live_out);
    let arms = [64, 96, DEFAULT];
    [
        1,
        mask(&[12, DEFAULT], fallback.iter().copied()),
        mask(&arms[..2], targets.iter().copied()),
        targets.len() as u32,
        u32::from(live.contains(&0)),
        u32::from(live.contains(&8)),
        u32::from(live.contains(&20)),
        u32::from(live.contains(&24)),
        mask(&arms, arms.into_iter().filter(|pc| live.contains(pc))),
        mask(&PCS, live),
        mask(&PCS, paths.live_in(R::T1, live_out)),
    ]
}

fn compare_layout(rows: &mut Rows, layout: usize, ops: [usize; 3], kill: usize) {
    let slot = [0, SET][kill];
    let ex = Example::new(layout, ops.map(|i| OPS[i]), slot);
    let contract = PsxPathContract {
        memory: Policy {
            readable: &[ByteSpan::new(TABLE, ex.bytes.len() as u32).unwrap()],
            writable: &[ByteSpan::new(OUTPUT, 4).unwrap()],
            protected: &[],
        },
        ..Default::default()
    };
    let result = ex
        .table()
        .verify_paths(&ex.tails, &contract)
        .unwrap_or_else(|e| panic!("layout {layout} ops {ops:?} slot {kill}: {e:?}"));
    graph(&result, layout);
    let [left, right, fallback] = ops.map(|i| i as u32);
    for live in [0, 1] {
        rows.check(
            "psx-dispatch",
            &[layout as u32, left, right, fallback, kill as u32, live],
            observe(&result, live != 0),
        );
    }
}

// Start from three identical arms, each storing t2. Vary the table,
// one instruction, a required grant, or a return boundary.
fn case(id: u32) -> u32 {
    let mut ex = Example::new(0, [STORE; 3], 0);
    match id {
        0 | 13 | 14 | 18 => {}
        1 => ex.tails.retain(|(pc, _)| !(96..108).contains(pc)),
        2 => ex.tails.retain(|(pc, _)| *pc < DEFAULT),
        3 => ex.tails.retain(|(pc, _)| *pc != 72),
        4 => ex.prefix.retain(|(pc, _)| *pc != 24),
        5 => ex.prefix.retain(|(pc, _)| *pc != 8),
        6 => ex.tails.extend(placed(160, &[JR_RA, 0])),
        7 => ex.replace(100, 0x0160_0008), // JR t3
        8 => ex.replace(64, 0x341f_0001),  // ORI ra,zero,1
        9 => ex.replace(128, 0x341d_0001), // ORI sp,zero,1
        10 => ex.replace(72, 0x8c0b_0100), // LW t3,0x100(zero) at exit
        11 => ex.replace(24, LOAD),
        12 => ex.replace(16, 0x0120_5021), // ADDU t2,t1,zero
        15 => ex.bytes = bytes(&[96, 64]), // right targets, wrong row order
        16 => {
            ex.expected = &[64, 72]; // row enters another return's slot
            ex.bytes = bytes(ex.expected);
            ex.tails.retain(|(pc, _)| !(96..108).contains(pc));
        }
        17 => ex.tails.retain(|(pc, _)| *pc != 132),
        19 => ex.replace(72, 0x341f_0001),
        // Compare an immediate use with the mature result in a JR slot.
        20 => {
            ex.tails.splice(..3, placed(64, &[LOAD, STORE, JR_RA, 0]));
        }
        21 => {
            ex.replace(64, LOAD);
            ex.replace(72, STORE);
        }
        22 => {
            ex = Example::new(0, [0; 3], 0);
            ex.replace(136, STORE);
        }
        _ => unreachable!(),
    }
    let protected = [ByteSpan::new(OUTPUT + 3, 1).unwrap()];
    let contract = PsxPathContract {
        memory: Policy {
            readable: &[ByteSpan::new(TABLE, if id == 13 { 7 } else { 8 }).unwrap()],
            writable: &[ByteSpan::new(OUTPUT, if id == 14 { 3 } else { 4 }).unwrap()],
            protected: if id == 18 { &protected } else { &[] },
        },
        ..Default::default()
    };
    let result = ex.table().verify_paths(&ex.tails, &contract);
    match (id, &result) {
        (8 | 9 | 19, Err(e)) => {
            let PsxPathError::Clobber { pc, register } = e else {
                panic!("unexpected register error {e:?}");
            };
            let expected = match id {
                8 => (64, R::RA),
                9 => (128, R::SP),
                _ => (72, R::RA),
            };
            assert_eq!((*pc, *register), expected);
        }
        (20, Err(e)) => assert!(matches!(e, PsxPathError::Pending(68)), "{e:?}"),
        (22, Ok(paths)) => assert_eq!(paths.live_in(R::T2, false), [0, 4, 8, 128, 132, 136].into()),
        _ => {}
    }
    u32::from(result.is_ok())
}

// Only in-range selectors execute PC 24. The default establishes the
// requested result independently in its return slot at PC 136.
fn returns(id: u32) -> u32 {
    let mut ex = Example::new(0, [0; 3], SET);
    ex.replace(136, SET);
    match id {
        0 | 7 | 8 => {}
        1 => ex.replace(24, 0x340a_0002),
        2 => ex.replace(136, 0x340a_0002),
        3 => ex.replace(136, 0),
        4..=6 => ex.replace(24, 0),
        9 => {
            ex.expected = &[64, 12]; // re-enter the lookup
            ex.bytes = bytes(ex.expected);
            ex.tails.retain(|(pc, _)| !(96..108).contains(pc));
        }
        10 | 11 => ex.replace(64, STORE),
        _ => unreachable!(),
    }
    // Only the final byte of the SW can alias the final table byte.
    let windows = [
        StorageWindow {
            logical: ByteSpan::new(0, OUTPUT + 3).unwrap(),
            space: 1,
            offset: 0,
        },
        StorageWindow {
            logical: ByteSpan::new(OUTPUT + 3, 1).unwrap(),
            space: 1,
            offset: if id == 10 { TABLE + 7 } else { OUTPUT + 3 },
        },
    ];
    let contract = PsxPathContract {
        entry: match id {
            5 => &[(R::T2, 1)],
            6 => &[(R::T2, 2)],
            _ => &[],
        },
        preserves: match id {
            7 => &[R::T2],
            8 => &[R::T3],
            _ => &[],
        },
        returns: if id == 7 { &[] } else { &[(R::T2, 1)] },
        memory: Policy {
            readable: &[ByteSpan::new(TABLE, 8).unwrap()],
            writable: &[ByteSpan::new(OUTPUT, 4).unwrap()],
            protected: &[],
        },
        windows: matches!(id, 10 | 11).then_some(&windows),
    };
    let result = ex.table().verify_paths(&ex.tails, &contract);
    if let (1..=4 | 6, Err(e)) = (id, &result) {
        assert!(
            matches!(
                e,
                PsxPathError::Result {
                    register: R::T2,
                    expected: 1,
                    ..
                }
            ),
            "{e:?}"
        );
    }
    u32::from(result.is_ok())
}

pub(super) fn compare(rows: &mut Rows) {
    for layout in 0..DESTINATIONS.len() {
        // The repeated-only table has no code at 96.
        let variants = if layout == 1 { 1 } else { OPS.len() };
        for left in 0..OPS.len() {
            for right in 0..variants {
                for fallback in 0..OPS.len() {
                    for kill in [0, 1] {
                        compare_layout(rows, layout, [left, right, fallback], kill);
                    }
                }
            }
        }
    }
    for id in 0..=22 {
        rows.check("psx-dispatch-case", &[id], [case(id)]);
    }
    for id in 0..=11 {
        rows.check("psx-dispatch-return", &[id], [returns(id)]);
    }
}
