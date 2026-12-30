//! A table dispatch with two possible JAL sites sharing one callee.
//! Compare contract admission separately from the graph of execution PCs.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterValue,
    calls::{
        Call, Contract,
        aliases::AliasError,
        limits::LimitError,
        storage::{PlacementError, StackPlacement},
    },
    dispatch::{Arm, ArmContract, ArmError, PsxCallError, PsxCalls, PsxPathError, PsxTable},
    memory::{Policy, Reason, StorageWindow},
};
use psx_r3000a::{Instruction, Location, Location::Gpr as G, Register as R, decode_word};

const DESTINATIONS: [&[u32]; 3] = [&[64, 128], &[64, 64], &[64, 128, 64]];
const FALLBACK: u32 = 192;
const TABLE: u32 = 256;
const CHILD: u32 = 320;
const OUTPUT: u32 = 512;
const SP: u32 = 0x8000;
const PCS: [u32; 27] = [
    0, 4, 8, 12, 16, 20, 24, 64, 68, 72, 76, 80, 84, 88, 92, 128, 132, 136, 140, 144, 148, 152,
    156, 192, 196, 320, 324,
];
const JR_RA: u32 = 0x03e0_0008;
const RESULT: u32 = 0x3402_0007; // ORI v0,zero,7
const SET_S0: u32 = 0x3410_0001; // ORI s0,zero,1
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

struct Example {
    rows: &'static [u32],
    prefix: Code,
    bodies: Vec<Code>,
}

impl Example {
    fn new(shape: usize, saved: u32, prep: usize) -> Self {
        let rows = DESTINATIONS[shape];
        let prefix = placed(
            0,
            &[
                0x2c88_0000 | rows.len() as u32, // SLTIU t0,a0,count
                0x1100_002e,                     // BEQ t0,zero,192
                0x0004_4080,                     // SLL t0,a0,2
                0x8d09_0100,                     // LW t1,256(t0)
                0,
                0x0120_0008,                            // JR t1
                [0, 0x340a_0001, 0x0140_5021, 0][prep], // NOP, ORI t2,1 or ADDU t2,t2,zero
            ],
        );
        // Keep definition order different from root and selector order.
        let mut bodies = vec![
            placed(CHILD, &[JR_RA, RESULT]),
            placed(FALLBACK, &[JR_RA, RESULT]),
        ];
        for entry in [128, 64] {
            if entry == 128 && shape == 1 {
                continue;
            }
            // Read t2 only on the second resume. The union of a shared
            // callee's successors must expose that demand to both callers.
            let gap = if entry == 128 && prep == 3 {
                0x0140_5821
            } else {
                0
            };
            bodies.push(placed(
                entry,
                &[
                    0x27bd_fff8,         // ADDIU sp,sp,-8
                    0xafbf_0000 | saved, // SW ra,saved(sp)
                    0x0c00_0050,         // JAL 320
                    0x3405_0001,         // ORI a1,zero,1
                    0x8fbf_0000 | saved, // LW ra,saved(sp)
                    gap,                 // NOP or ADDU t3,t2,zero
                    JR_RA,
                    0x27bd_0008, // ADDIU sp,sp,8
                ],
            ));
        }
        Self {
            rows,
            prefix,
            bodies,
        }
    }

    fn replace(&mut self, pc: u32, word: u32) {
        let (_, op) = self
            .prefix
            .iter_mut()
            .chain(self.bodies.iter_mut().flatten())
            .find(|(at, _)| *at == pc)
            .unwrap();
        *op = decode_word(word, pc).unwrap();
    }

    fn control(id: u32) -> Self {
        let mut ex = Self::new(usize::from(matches!(id, 16..=18 | 24)), 4, 0);
        match id {
            1 => ex.bodies.retain(|body| body[0].0 != CHILD),
            2 => ex.replace(76, 0x3405_0002), // ORI a1,zero,2
            3 => ex.replace(76, 0),
            4 => ex.replace(76, 0x341f_0001), // ORI ra,zero,1
            5 => ex.replace(324, RESULT + 1),
            6 => ex.replace(196, RESULT + 1),
            8 => ex.replace(80, 0x8fbf_0000), // saved at 4, restored at 0
            9 => ex.replace(84, 0x03e0_1821), // ADDU v1,ra,zero in load delay
            10 => ex.replace(92, 0),
            21 => ex.replace(24, 0x3405_0005), // ORI a1,zero,5 before arm entry
            25..=28 => ex.bodies[0] = placed(CHILD, &[0xac0a_0200, JR_RA, RESULT]),
            32 => ex.replace(24, SET_S0),
            33 => ex.bodies[0] = placed(CHILD, &[SET_S0, JR_RA, RESULT]),
            0 | 7 | 11..=20 | 22..=24 | 29..=31 | 34 => {}
            _ => unreachable!(),
        }
        ex
    }

    fn verify(&self, id: u32) -> Result<PsxCalls, PsxCallError> {
        let bytes: Vec<_> = self.rows.iter().flat_map(|pc| pc.to_le_bytes()).collect();
        let table = PsxTable {
            code: &self.prefix,
            base: TABLE,
            bytes: &bytes,
            expected: self.rows,
            fallback: FALLBACK,
        };
        let preserve: &[Location] = match id {
            29..=33 => &[G(R::S0)],
            34 => &[G(R::T0)],
            _ => &[],
        };
        let child = [(G(R::A1), 1..=1)];
        let argument = [(G(R::A1), 5..=5)];
        let zero = [(G(R::A0), 0..=0)];
        let one = [(G(R::A0), 1..=1)];
        let both = [(G(R::A0), 0..=1)];
        let outside = [(G(R::A0), 2..=2)];
        let results = [(G(R::V0), RegisterValue::Constant(7))];
        let arms: Vec<_> = self
            .bodies
            .iter()
            .map(|body| {
                let entry = body[0].0;
                let contract = Contract {
                    stack_arguments: match (id, entry) {
                        (11, CHILD) => 8,
                        (12, CHILD) => 4,
                        _ => 0,
                    },
                    requires: match (id, entry) {
                        (4, CHILD) => &[], // isolate the link clobber
                        (_, CHILD) => &child,
                        (16 | 19, 64) => &zero,
                        (17, 64) | (19, 128) => &one,
                        (18, 64) => &both,
                        (20, FALLBACK) => &outside,
                        (21..=23, 64) => &argument,
                        _ => &[],
                    },
                    preserves: match (id, entry) {
                        (30, CHILD) | (31, FALLBACK) => &[],
                        _ => preserve,
                    },
                    returns: &results,
                    ..Default::default()
                };
                Arm {
                    entry,
                    code: body,
                    contract,
                }
            })
            .collect();
        let windows = windows(id);
        let allocation = if id == 14 { 7 } else { 8 };
        let reads = if matches!(id, 15 | 24) {
            7
        } else {
            bytes.len() as u32
        };
        let writes = [ByteSpan::new(OUTPUT, if id == 26 { 3 } else { 4 }).unwrap()];
        let contract = ArmContract {
            alignment: 8,
            stack_limit: if id == 13 { 7 } else { 8 },
            placement: StackPlacement {
                sp: SP,
                allocation: ByteSpan::new(SP - allocation, allocation).unwrap(),
                windows: &windows,
                protected: &[],
            },
            preserves: preserve,
            returns: &[(G(R::V0), if id == 7 { 8 } else { 7 })],
            memory: Policy {
                readable: &[ByteSpan::new(TABLE, reads).unwrap()],
                writable: if matches!(id, 25..=28) { &writes } else { &[] },
                protected: &[],
            },
        };
        let input = [(R::A1, 5)];
        table.verify_calls(if id == 23 { &input } else { &[] }, &arms, &contract)
    }
}

// Only the final byte of the child's SW can alias the immutable table
// or the saved link in its caller's live frame.
fn windows(id: u32) -> [StorageWindow; 3] {
    let last = OUTPUT + 3;
    let window = |first, len, offset| StorageWindow {
        logical: ByteSpan::new(first, len).unwrap(),
        offset,
        space: 0,
    };
    let target = match id {
        27 => TABLE + 7,
        28 => SP - 1,
        _ => last,
    };
    [
        window(0, last, 0),
        window(last, 1, target),
        window(last + 1, u32::MAX - last, last + 1),
    ]
}

fn mask(domain: &[u32], values: impl IntoIterator<Item = u32>) -> u32 {
    values.into_iter().fold(0, |bits, pc| {
        let index = domain
            .iter()
            .position(|&v| v == pc)
            .unwrap_or_else(|| panic!("unexpected PC {pc:#x} in {domain:x?}"));
        bits | (1 << index)
    })
}

fn inspect(calls: &PsxCalls, shape: usize) {
    let paths = calls.paths();
    let arms = calls.arms();
    let proof = arms.proof();
    assert_eq!(paths.dispatch().cases(), DESTINATIONS[shape]);
    assert_eq!(paths.dispatch().fallback(), FALLBACK);
    assert_eq!(proof.assumptions().next(), None);
    let edges = |pc, expected: &[u32]| {
        assert_eq!(paths.successors(pc), Some(expected), "successors of {pc}");
    };
    for pc in [0, 4, 12, 16, 20, FALLBACK, CHILD] {
        edges(pc, &[pc + 4]);
    }
    edges(8, &[12, FALLBACK]);
    edges(FALLBACK + 4, &[]);
    if shape == 1 {
        assert_eq!(arms.roots(), [64, FALLBACK]);
        edges(24, &[64]);
        edges(CHILD + 4, &[80]);
        for pc in (128..160).step_by(4) {
            assert_eq!(paths.successors(pc), None);
        }
        assert_eq!(proof.calls(128), None);
    } else {
        assert_eq!(arms.roots(), [64, 128, FALLBACK]);
        edges(24, &[64, 128]);
        edges(CHILD + 4, &[80, 144]);
    }
    for &root in arms.roots() {
        if root == FALLBACK {
            continue;
        }
        for offset in [0, 4, 8, 16, 20, 24] {
            edges(root + offset, &[root + offset + 4]);
        }
        edges(root + 12, &[CHILD]);
        edges(root + 28, &[]);
        assert_eq!(
            proof.calls(root).unwrap(),
            [Call {
                site: root + 8,
                target: CHILD,
                depth: 8,
            }]
        );
        assert_eq!(
            proof.reachable(root).unwrap().collect::<Vec<_>>(),
            [root, CHILD]
        );
        assert_eq!(proof.stack(root).unwrap().bound(), Some(8));
    }
    for leaf in [FALLBACK, CHILD] {
        assert!(proof.calls(leaf).unwrap().is_empty());
        assert_eq!(proof.stack(leaf).unwrap().bound(), Some(0));
    }
    for &pc in arms.roots().iter().chain([&CHILD]) {
        assert!(proof.callbacks(pc).unwrap().is_empty());
    }
}

fn observe(calls: &PsxCalls, out: bool) -> [u32; 9] {
    let paths = calls.paths();
    let arms = calls.arms();
    let live = |reg| mask(&PCS, paths.live_in(reg, out));
    [
        arms.peak(),
        mask(&[64, 128, FALLBACK], arms.roots().iter().copied()),
        mask(
            &[80, 144],
            paths.successors(CHILD + 4).unwrap().iter().copied(),
        ),
        live(R::T1),
        live(R::RA),
        live(R::SP),
        live(R::A1),
        live(R::V0),
        live(R::T2),
    ]
}

// A rejection counts only when it identifies the obligation being varied.
fn rejected(id: u32, error: &PsxCallError) {
    use ArmError::{Argument, Calls, Preserve, Return, Storage, Write};
    use PsxCallError::{Arms, Path};
    use PsxPathError::{Access, Clobber};
    match (id, error) {
        (1..=6 | 8..=11 | 30 | 33, Arms(Calls(_))) => {}
        (
            7,
            Arms(Return {
                location: G(R::V0), ..
            }),
        ) => {}
        (
            13,
            Arms(Storage(AliasError::Placement(PlacementError::Limit(LimitError::Exceeded {
                peak: 8,
                limit: 7,
            })))),
        ) => {}
        (14, Arms(Storage(AliasError::Placement(PlacementError::Outside { bytes })))) => {
            assert_eq!(*bytes, ByteSpan::new(SP - 8, 8).unwrap())
        }
        (
            15 | 24,
            Path(Access {
                pc: 12,
                reason: Reason::Outside { bytes },
            }),
        ) => assert_eq!(*bytes, ByteSpan::new(TABLE + 4, 4).unwrap()),
        (
            16 | 17,
            Arms(Argument {
                entry: 64,
                location: G(R::A0),
                ..
            }),
        )
        | (
            20,
            Arms(Argument {
                entry: FALLBACK,
                location: G(R::A0),
                ..
            }),
        )
        | (
            22,
            Arms(Argument {
                entry: 64,
                location: G(R::A1),
                ..
            }),
        ) => {}
        (
            26,
            Arms(Write {
                entry: CHILD,
                site: CHILD,
                reason: Reason::Outside { bytes },
            }),
        ) => assert_eq!(*bytes, ByteSpan::new(OUTPUT, 4).unwrap()),
        (
            27 | 28,
            Arms(Storage(AliasError::Alias {
                entry: CHILD,
                site: CHILD,
                address,
                other,
                ..
            })),
        ) => {
            assert_eq!(*address, OUTPUT + 3);
            assert_eq!(*other, if id == 27 { TABLE + 7 } else { SP - 1 });
        }
        (
            31,
            Arms(Preserve {
                entry: FALLBACK,
                location: G(R::S0),
            }),
        ) => {}
        (
            32,
            Path(Clobber {
                pc: 24,
                register: R::S0,
            }),
        )
        | (
            34,
            Path(Clobber {
                pc: 0 | 8,
                register: R::T0,
            }),
        ) => {}
        _ => panic!("unexpected rejection for case {id}: {error:?}"),
    }
}

fn control(id: u32) -> u32 {
    match Example::control(id).verify(id) {
        Ok(_) => 1,
        Err(e) => {
            rejected(id, &e);
            0
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for shape in 0..DESTINATIONS.len() {
        for saved in [0, 4] {
            let count = if shape == 1 { 3 } else { 4 };
            for prep in 0..count {
                let calls = Example::new(shape, saved, prep)
                    .verify(0)
                    .unwrap_or_else(|e| panic!("shape {shape}, saved {saved}, prep {prep}: {e:?}"));
                inspect(&calls, shape);
                for out in [0, 1] {
                    rows.check(
                        "psx-call",
                        &[shape as u32, saved, prep as u32, out],
                        observe(&calls, out == 1),
                    );
                }
            }
        }
    }
    for id in 0..=34 {
        rows.check("psx-call-case", &[id], [control(id)]);
    }
}
