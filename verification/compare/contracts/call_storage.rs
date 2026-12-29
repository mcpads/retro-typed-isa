//! Place a PSX stack containing a budgeted external call, a writable
//! argument area and a nonadjacent output word. A second definition can
//! still alias stack storage despite never running from the first root.
use super::Rows;
use program_analysis::{
    ByteSpan,
    calls::{
        Contract, Function, Permit, Proof,
        limits::{Boundary, LimitCertificate, LimitError},
        storage::{PlacementError, StackPlacement, StackTarget},
        verify_psx_with_words,
    },
    memory::{StorageError, StorageWindow},
};
use psx_r3000a::{Instruction, Location::Gpr, Register, decode_word};

const A: u32 = 0x1000;
const C: u32 = 0x3000;
const EXTERNAL: u32 = 0x4000;
const PROTECTED: u32 = 0x5000;
const WORD: u32 = 0x6000;
const LITERAL: u32 = 0x7000;
const SP: u32 = 0x8000;

fn place<const N: usize>(pc: u32, code: [u32; N]) -> [(u32, Instruction); N] {
    std::array::from_fn(|i| {
        let at = pc + 4 * i as u32;
        (at, decode_word(code[i], at).unwrap())
    })
}

fn fixture() -> Proof {
    // IDT R30xx Appendix A. The SW of s1 uses the original SP.
    // JAL suspends the adjusted SP and the LW delay restores it.
    let root = place(
        A,
        [
            0xafb1_0010,
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_1000,
            0,
            0x8fbf_0004,
            0x27bd_0008,
            0x03e0_0008,
            0,
        ],
    );
    let detached = place(C, [0x03e0_0008, 0]);
    let contract = Contract {
        stack_arguments: 8,
        saves: &[(16, Gpr(Register::S1))],
        ..Contract::default()
    };
    verify_psx_with_words(
        &[
            Function::new(C, &detached, Contract::default()),
            Function::external(EXTERNAL, Contract::default()),
            Function::new(A, &root, contract),
        ],
        8,
        &[(LITERAL, [0; 4])],
        &[WORD],
        |_| Permit::Reject,
    )
    .unwrap()
    .graph
}

fn span(low: u32, high: u32) -> ByteSpan {
    ByteSpan::new(low, high - low + 1).unwrap()
}

fn interval(part: Option<ByteSpan>) -> [u32; 2] {
    part.map_or([0, 0], |p| [p.first(), p.last()])
}

fn check(
    graph: &Proof,
    entry: u32,
    sp: u32,
    allocation: ByteSpan,
    windows: &[StorageWindow],
    certified: bool,
) -> Result<Vec<u32>, PlacementError> {
    let protected = [span(PROTECTED, PROTECTED + 3)];
    let placement = StackPlacement {
        sp,
        allocation,
        windows,
        protected: &protected,
    };
    let allowance = [(Boundary::External(EXTERNAL), 16)];
    let (limit, budgets) = if entry == A {
        (24, &allowance[..])
    } else {
        (0, &[][..])
    };
    // The independent offer uses the fixture's eight suspended bytes
    // plus sixteen external bytes, or the empty detached definition.
    let claim = |peak| LimitCertificate {
        peaks: [(entry, peak)].into(),
    };
    let run = |cap, table: &[(Boundary, u32)]| {
        if certified {
            claim(limit).check_storage(graph, entry, cap, table, placement)
        } else {
            graph.verify_stack_storage(entry, cap, table, placement)
        }
    };
    let result = run(limit, budgets)?;
    // Extra caller capacity cannot enlarge the required reservation.
    assert_eq!(run(u32::MAX, budgets).unwrap(), result);
    assert_eq!(result.report.root(), entry);
    assert_eq!(result.report.assumptions(), budgets);
    assert_eq!(result.private.is_some(), entry == A);
    assert_eq!(result.arguments.is_some(), entry == A);
    assert_eq!(result.saves.len(), usize::from(entry == A));
    if certified {
        for bad in [limit.checked_sub(1), Some(limit + 1)]
            .into_iter()
            .flatten()
        {
            assert_eq!(
                claim(bad).check_storage(graph, entry, u32::MAX, budgets, placement),
                Err(PlacementError::Limit(LimitError::WrongPeak {
                    entry,
                    claimed: bad,
                    required: limit,
                }))
            );
        }
    }

    // Every otherwise valid placement must still check the selected
    // root's caller budget and exact set of external assumptions.
    if entry == A {
        assert!(matches!(
            run(23, budgets),
            Err(PlacementError::Limit(LimitError::Exceeded {
                peak: 24,
                limit: 23
            }))
        ));
        assert!(matches!(
            run(24, &[]),
            Err(PlacementError::Limit(LimitError::Missing(
                Boundary::External(EXTERNAL)
            )))
        ));
    } else {
        assert!(matches!(
            run(0, &allowance),
            Err(PlacementError::Limit(LimitError::Unexpected(
                Boundary::External(EXTERNAL)
            )))
        ));
    }
    let mut observed = vec![1, result.report.peak()];
    observed.extend(interval(result.private));
    observed.extend(interval(result.arguments));
    observed.extend(interval(result.saves.first().copied()));
    Ok(observed)
}

fn compare_both(
    rows: &mut Rows,
    tag: &'static str,
    input: &[u32],
    read: impl Fn(bool) -> Vec<u32>,
) {
    let direct = read(false);
    let certified = read(true);
    let expected = rows.expected(tag, input);
    assert_eq!(direct, expected, "{tag} {input:?} direct");
    assert_eq!(certified, expected, "{tag} {input:?} certified");
}

fn bounds(graph: &Proof, rows: &mut Rows) {
    let identity = [0, 0x8000_0000].map(|base| StorageWindow {
        logical: span(base, base + 0x7fff_ffff),
        space: 0,
        offset: base,
    });
    let mut one = |root: u32, sp: u32, low: u32, high: u32| {
        let area = span(low, high);
        let entry = [A, C][root as usize];
        compare_both(
            rows,
            "call-placement",
            &[root, sp, low, high],
            |certified| match check(graph, entry, sp, area, &identity, certified) {
                Ok(out) => out,
                Err(e) => {
                    match e {
                        PlacementError::Alignment {
                            sp: reported,
                            alignment,
                        } => {
                            assert_eq!((reported, alignment), (sp, 8));
                            assert_ne!(sp & 7, 0);
                        }
                        PlacementError::Range => {
                            assert!(
                                entry == A && (sp < 24 || u64::from(sp) + 19 > u64::from(u32::MAX))
                            )
                        }
                        PlacementError::Outside { bytes } => {
                            assert!(entry == A && !area.contains(bytes));
                            // A single outside byte must still identify the
                            // entire private, argument or save reservation.
                            let relative = |p| i64::from(p) - i64::from(sp);
                            assert!(matches!(
                                (relative(bytes.first()), relative(bytes.last())),
                                (-24, -1) | (0, 7) | (16, 19)
                            ));
                        }
                        _ => panic!("unexpected placement rejection at {sp:#x}: {e:?}"),
                    }
                    vec![0]
                }
            },
        );
    };
    for root in 0..2 {
        for sp in [0, 16, 28, 24, 32, SP, 0xffff_ffe8, 0xffff_fff0, 0xffff_fff8] {
            one(root, sp, 0, 0xffff_fffe);
        }
    }
    for low in [SP - 24, SP - 23] {
        for high in [SP + 18, SP + 19] {
            one(0, SP, low, high);
        }
    }
    // The empty root needs no storage at its SP.
    one(1, SP, EXTERNAL, EXTERNAL + 7);
}

fn is_stack(p: u32) -> bool {
    (SP - 24..SP + 8).contains(&p) || (SP + 16..SP + 20).contains(&p)
}

fn physical(graph: &Proof, source: u32, target: u32, space: u32, certified: bool) -> Vec<u32> {
    // Leave SP+8 through SP+15 unmapped. The third selector removes
    // one required byte. Otherwise redirect exactly one byte in either
    // the original storage space or a different one.
    let windows: Vec<_> = [
        A..A + 36,
        C..C + 8,
        WORD..WORD + 4,
        LITERAL..LITERAL + 4,
        PROTECTED..PROTECTED + 4,
        SP - 24..SP + 8,
        SP + 16..SP + 20,
    ]
    .into_iter()
    .flatten()
    .filter(|&p| space != 2 || p != source)
    .map(|p| {
        let (space, offset) = if p == source { (space, target) } else { (0, p) };
        StorageWindow {
            logical: span(p, p),
            space,
            offset,
        }
    })
    .collect();
    let error = match check(graph, A, SP, span(SP - 24, SP + 19), &windows, certified) {
        Ok(out) => return out,
        Err(e) => e,
    };
    let pair = |a, b| {
        assert_eq!(space, 0);
        assert_ne!(source, target);
        assert!((a, b) == (source, target) || (a, b) == (target, source));
    };
    match error {
        PlacementError::Storage(StorageError::Unmapped(p)) => assert_eq!((space, p), (2, source)),
        PlacementError::Storage(StorageError::Overlap { first, second }) => {
            pair(first, second);
            assert!(!is_stack(first) && !is_stack(second));
        }
        PlacementError::Alias {
            address,
            other,
            target: kind,
        } => {
            pair(address, other);
            assert!(is_stack(address));
            let expected = match other {
                p if is_stack(p) => StackTarget::Stack,
                p if (WORD..WORD + 4).contains(&p) => StackTarget::Word(WORD),
                p if (LITERAL..LITERAL + 4).contains(&p) => StackTarget::Literal(LITERAL),
                p if (PROTECTED..PROTECTED + 4).contains(&p) => StackTarget::Protected(0),
                _ => StackTarget::Instruction(other & !3),
            };
            assert_eq!(kind, expected);
        }
        _ => panic!("unexpected storage rejection: {error:?}"),
    }
    vec![0]
}

pub(super) fn compare(rows: &mut Rows) {
    let graph = fixture();
    bounds(&graph, rows);
    let mut run = |source, target, space| {
        compare_both(
            rows,
            "call-placement-map",
            &[source, target, space],
            |certified| physical(&graph, source, target, space, certified),
        )
    };
    for source in [SP - 24, SP + 19, C + 7, PROTECTED + 3] {
        for target in [
            SP - 24,
            SP - 1,
            SP + 7,
            SP + 8,
            SP + 16,
            SP + 19,
            A + 35,
            C + 7,
            WORD + 3,
            LITERAL + 3,
            PROTECTED,
            PROTECTED + 3,
        ] {
            for space in 0..=1 {
                run(source, target, space);
            }
        }
    }
    for source in [
        SP - 24,
        SP - 1,
        SP + 7,
        SP + 19,
        A + 35,
        C + 7,
        WORD + 3,
        LITERAL + 3,
        PROTECTED + 3,
    ] {
        run(source, 0, 2);
    }
}
