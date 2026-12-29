//! A PSX return slot writes logical 0x1700. Its physical destination can
//! overlap a word at 0x700 even when the logical no-write query succeeds.
use super::Rows;
use program_analysis::{
    ByteSpan,
    calls::{
        Contract, Function, Permit, Proof,
        aliases::{AliasError, StoreSpan},
        limits::{Boundary, LimitError},
        storage::{PlacementError, StackPlacement, StackTarget},
        verify_psx_with_words,
        word_writes::{WordWrite, WriteError},
    },
    memory::{StorageError, StorageWindow},
};
use psx_r3000a::{Instruction, Location, MemoryLocation, Register, decode_word};

const A: u32 = 0x1000;
const B: u32 = 0x2000;
const C: u32 = 0x3000;
const EXTERNAL: u32 = 0x4000;
const SP: u32 = 0x8000;
const SOURCE: u32 = 0x1700;
const PROTECTED: u32 = 0x800;
const JR: u32 = 0x03e0_0008;
const SW: u32 = 0xac00_1700;

fn place(pc: u32, words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &word)| {
            let at = pc + 4 * i as u32;
            (at, decode_word(word, at).unwrap())
        })
        .collect()
}

fn site(form: u32) -> (u32, u32) {
    match form {
        1 => (B, B + 4),
        2 => (C, C + 4),
        6 => (A, A + 16),
        _ => (A, A + 4),
    }
}

fn tracked(form: u32) -> Option<u32> {
    match form {
        5 | 7 => Some(0x500),
        10 => Some(0x700),
        _ => None,
    }
}

fn fixture(form: u32) -> Proof {
    // MIPS I words with explicit branch and load slots, cross-checked
    // independently using llvm-mc -triple=mipsel-unknown-none -mcpu=mips1.
    let root = match form {
        0 => place(A, &[JR, SW]),
        1 | 3 | 6 => {
            let jal = if form == 3 { 0x0c00_1000 } else { 0x0c00_0800 };
            let slot = if form == 6 { SW } else { 0 };
            place(
                A,
                &[
                    0,
                    0x27bd_fff8,
                    0xafbf_0004,
                    jal,
                    slot,
                    0x8fbf_0004,
                    0x27bd_0008,
                    JR,
                    0,
                ],
            )
        }
        2 => place(A, &[JR, 0]),
        4 => place(A, &[JR, 0xac80_0000]), // SW zero,0(a0) with no bound
        5 | 7 => place(A, &[JR, 0xac00_0500]),
        8 => place(A, &[JR, 0xa080_0000]), // SB zero,0(a0) for four possible bytes
        9 => place(A, &[JR, 0xa000_1700]), // SB zero,0x1700(zero)
        10 => place(A, &[JR, 0xac00_0700]),
        _ => unreachable!(),
    };
    let callee = place(B, &[JR, if form == 1 { SW } else { 0 }]);
    let detached = place(C, &[JR, if form == 2 { SW } else { 0 }]);
    let bounds = [(Location::Gpr(Register::A0), SOURCE..=SOURCE + 3)];
    let entry = Contract {
        requires: if form == 8 { &bounds } else { &[] },
        ..Contract::default()
    };
    let mut functions = vec![
        Function::new(C, &detached, Contract::default()),
        Function::new(A, &root, entry),
    ];
    match form {
        1 | 6 => functions.push(Function::new(B, &callee, Contract::default())),
        3 => functions.push(Function::external(EXTERNAL, Contract::default())),
        _ => {}
    }
    // Grant only the fixture's designated non-stack access. The
    // disjointness obligation still needs a physical map.
    let (base, displacement) = match form {
        4 | 8 => (Register::A0, 0),
        _ => (Register::ZERO, tracked(form).unwrap_or(SOURCE) as i16),
    };
    let operand = Location::Memory(MemoryLocation {
        base,
        displacement,
        byte_len: if matches!(form, 8 | 9) { 1 } else { 4 },
        merge: None,
    });
    verify_psx_with_words(&functions, 8, &[(0x600, [0; 4])], &[0x500, 0x700], |s| {
        if form == 3 || (s.entry, s.pc) != site(form) || *s.location != operand {
            return Permit::Reject;
        }
        tracked(form).map_or(Permit::Disjoint, Permit::Word)
    })
    .unwrap()
    .graph
}

fn bytes(start: u32, width: u32) -> ByteSpan {
    ByteSpan::new(start, width).unwrap()
}

#[derive(Debug, Clone, Copy)]
struct Case {
    form: u32,
    target: u32,
    space: u32,
}

impl Case {
    fn windows(self) -> [StorageWindow; 4] {
        // Redirect just four bytes, splitting the view at the midpoint.
        // Selector 2 removes the final byte. In form 7 the redirect moves
        // the protection over a tracked word which the slot itself writes.
        let start = if self.form == 7 { PROTECTED } else { SOURCE };
        let end = start + 4;
        let space = u32::from(self.space == 1);
        let map = |first, width, space, offset| StorageWindow {
            logical: bytes(first, width),
            space,
            offset,
        };
        [
            map(0, start, 0, 0),
            map(start, 2, space, self.target),
            map(
                start + 2,
                if self.space == 2 { 1 } else { 2 },
                space,
                self.target + 2,
            ),
            map(end, u32::MAX - end + 1, 0, end),
        ]
    }

    fn depth(self) -> u32 {
        if matches!(self.form, 1 | 3 | 6) { 8 } else { 0 }
    }

    fn store(self) -> StoreSpan {
        let (entry, site) = site(self.form);
        let word = tracked(self.form);
        // Both SW and the union over the four SB inputs cover four bytes.
        let width = if self.form == 9 { 1 } else { 4 };
        StoreSpan {
            entry,
            site,
            word,
            bytes: bytes(word.unwrap_or(SOURCE), width),
        }
    }

    fn collision(self, address: u32, other: u32) -> StackTarget {
        assert_eq!(self.space, 0);
        if self.form == 7 {
            assert!((PROTECTED..PROTECTED + 4).contains(&other));
            assert_eq!(address, self.target + (other - PROTECTED));
            return StackTarget::Protected(0);
        }
        assert_eq!(other, self.target + (address - SOURCE));
        match other {
            0x500..=0x503 => StackTarget::Word(0x500),
            0x600..=0x603 => StackTarget::Literal(0x600),
            0x700..=0x703 => StackTarget::Word(0x700),
            0x800..=0x803 => StackTarget::Protected(0),
            0x7ff8..=0x7fff if self.depth() == 8 => StackTarget::Stack,
            A..=0x1007 | C..=0x3007 => StackTarget::Instruction(other & !3),
            0x1008..=0x1023 | B..=0x2007 if matches!(self.form, 1 | 6) => {
                StackTarget::Instruction(other & !3)
            }
            _ => panic!("unreserved conflict byte {other:#x} in {self:?}"),
        }
    }

    fn rejected(self, error: AliasError, words: &[u32]) {
        match error {
            AliasError::Open(Boundary::External(EXTERNAL)) => assert_eq!(self.form, 3),
            AliasError::Unresolved { entry, site } => {
                assert_eq!((self.form, entry, site), (4, A, A + 4))
            }
            AliasError::Unmapped {
                entry,
                site: pc,
                address,
            } => {
                assert_eq!((entry, pc), site(self.form));
                assert_eq!((self.space, address), (2, SOURCE + 3));
                assert!(matches!(self.form, 0 | 1 | 6 | 8));
            }
            AliasError::Placement(PlacementError::Storage(StorageError::Unmapped(p))) => {
                assert_eq!((self.form, self.space, p), (7, 2, PROTECTED + 3));
            }
            AliasError::Alias {
                entry,
                site: pc,
                address,
                other,
                target,
            } => {
                let expected = self.store();
                assert_eq!((entry, pc), (expected.entry, expected.site));
                assert!(expected.bytes.contains(bytes(address, 1)));
                assert_eq!(target, self.collision(address, other));
            }
            AliasError::Words(WriteError::Written(actual)) => {
                let address = tracked(self.form).unwrap();
                assert!(words.contains(&address));
                assert_eq!(
                    actual,
                    WordWrite {
                        entry: A,
                        site: A + 4,
                        address
                    }
                );
            }
            e => panic!("unexpected rejection {e:?} in {self:?} for {words:?}"),
        }
    }

    fn inspect(self, graph: &Proof, rows: &mut Rows) {
        let windows = self.windows();
        let layout = StackPlacement {
            sp: SP,
            allocation: bytes(SP - 8, 8),
            windows: &windows,
            protected: &[bytes(PROTECTED, 4)],
        };
        let check = |limit, words: &[u32]| {
            if words.is_empty() {
                graph.verify_store_aliases(A, limit, layout)
            } else {
                graph.verify_words_untouched_mapped(A, words, limit, layout)
            }
        };
        let query = |words: &[u32]| match check(self.depth(), words) {
            Ok(checked) => {
                assert_eq!(checked.stack.report.root(), A);
                assert_eq!(checked.stack.report.peak(), self.depth());
                if self.form == 2 {
                    assert!(checked.stores.is_empty());
                } else {
                    assert_eq!(checked.stores, [self.store()]);
                }
                1
            }
            Err(e) => {
                self.rejected(e, words);
                0
            }
        };
        let outcomes = [query(&[]), query(&[0x700]), query(&[0x500])];
        let expected = rows.expected("call-alias", &[self.form, self.target, self.space]);
        assert_eq!(outcomes.as_slice(), expected, "{self:?}");
        if matches!(self.form, 1 | 6) && expected[0] == 1 {
            // A physical proof cannot waive the caller's stack limit.
            for words in [&[][..], &[0x700][..]] {
                assert!(matches!(
                    check(7, words),
                    Err(AliasError::Placement(PlacementError::Limit(
                        LimitError::Exceeded { peak: 8, limit: 7 }
                    )))
                ));
            }
        }
        assert_eq!(
            query(&[0x700, 0x500]),
            expected[1] & expected[2],
            "{self:?}"
        );
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for form in 0..=10 {
        let graph = fixture(form);
        if form == 0 {
            // The purely logical check cannot distinguish any views of 0x1700.
            graph.verify_words_untouched(A, &[0x700]).unwrap();
        }
        let mut run = |target, space| {
            Case {
                form,
                target,
                space,
            }
            .inspect(&graph, rows)
        };
        let targets: &[u32] = if matches!(form, 0 | 1 | 6) {
            &[
                0x4fd, 0x500, 0x503, 0x504, 0x600, 0x603, 0x6fc, 0x6fd, 0x700, 0x703, 0x704, 0x803,
                0x1007, 0x1023, 0x1700, 0x2007, 0x3007, 0x7ff5, 0x7fff, 0x8000,
            ]
        } else {
            &[0x500, 0x503, 0x504, 0x700, 0x1700]
        };
        for &target in targets {
            run(target, 0);
            run(target, 1);
        }
        run(0x1700, 2);
        if matches!(form, 8 | 9) {
            run(0x6fd, 0);
            run(0x4fd, 0);
        }
    }
}
