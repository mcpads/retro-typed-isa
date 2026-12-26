//! Independent SH-4 arrivals at a pointer load, its consumer and a second fragment.
use program_analysis::{
    AnalysisError, ByteSpan,
    memory::{
        EntryErrors, ExitSite, Image, ImageEntry, ImageError, ImagePart, Policy, Reason, Violation,
    },
};
use sh4::{
    AnalysisPoint, FloatBank, GeneralRegisterBank as Bank, Instruction as I, Location,
    Register as R, Sh4Pr0Sz0 as Cpu,
};
use typed_isa_core::FlowError;

const ALL: Policy<'static> = Policy {
    readable: &[ByteSpan::ALL],
    writable: &[ByteSpan::ALL],
    protected: &[],
};
// Deliberately different orders for the inventory, addresses and discovery.
const CODE: [(u32, I); 6] = [
    (0x8004, I::Rts),
    (0x8006, I::Nop),
    (
        0x8002,
        I::MovLStore {
            rm: R::R3,
            rn: R::R1,
        },
    ),
    (0x8000, I::MovLPcRel { disp: 3, rn: R::R1 }),
    (0x8100, I::Nop),
    (0x8200, I::Nop),
];
const WORDS: [(u32, [u8; 4]); 1] = [(0x8010, 0x8020u32.to_le_bytes())];

fn point(pc: u32) -> AnalysisPoint {
    AnalysisPoint::for_profile::<Cpu>(pc, Bank::Primary, FloatBank::Primary)
}

#[test]
fn reachability_and_independent_starts_are_distinct() {
    let image = Image::<Cpu>::new(&CODE)
        .with_literals(&WORDS)
        .prepare()
        .unwrap();
    let r1 = Location::General(point(0x8000).general_register(R::R1));
    let entries = [
        ImageEntry {
            point: point(0x8100),
            locations: &[],
            inputs: &[],
        },
        ImageEntry {
            point: point(0x8000),
            locations: &[r1],
            inputs: &[],
        },
        ImageEntry {
            point: point(0x8002),
            locations: &[r1],
            inputs: &[(r1, 0x8030)],
        },
        ImageEntry {
            point: point(0x8002),
            locations: &[r1],
            inputs: &[(r1, 0x8040)],
        },
    ];
    let report = image.verify_entries(&entries, &ALL).unwrap();
    let analyses = report.analyses();
    assert_eq!(analyses.len(), 4);
    for (case, store, dest) in [(1, 1, 0x8020), (2, 0, 0x8030), (3, 0, 0x8040)] {
        let analysis = &analyses[case];
        assert_eq!(analysis.graph().input_index(store), Some(2));
        assert_eq!(
            analysis.memory_operands(store).unwrap()[0].bytes,
            Ok(ByteSpan::new(dest, 4).unwrap())
        );
    }
    assert_eq!(report.unreached_inputs(), &[5]);
    let banked = AnalysisPoint::for_profile::<Cpu>(0x8002, Bank::Banked, FloatBank::Primary);
    let required = [
        point(0x8000),
        point(0x8004),
        point(0x8002),
        banked,
        point(0x8200),
    ];
    assert_eq!(
        report.missing_points(&required).collect::<Vec<_>>(),
        [1, 3, 4]
    );
    assert_eq!(
        report.opaque_exits().collect::<Vec<_>>(),
        [1, 2, 3].map(|entry| ExitSite {
            entry,
            input: 1,
            slot_owner: Some(0)
        })
    );
    assert_eq!(
        report.external_exits().collect::<Vec<_>>(),
        [(
            ExitSite {
                entry: 0,
                input: 4,
                slot_owner: None
            },
            &point(0x8102)
        )]
    );
}

#[test]
fn a_direct_start_at_the_slot_has_no_pending_transfer() {
    // The same NOP is either the slot of RTS or an ordinary instruction.
    let image = Image::<Cpu>::new(&CODE[..2]).prepare().unwrap();
    let entries = [0x8004, 0x8006].map(|pc| ImageEntry {
        point: point(pc),
        locations: &[],
        inputs: &[],
    });
    let report = image.verify_entries(&entries, &ALL).unwrap();
    assert_eq!(
        report.opaque_exits().collect::<Vec<_>>(),
        [ExitSite {
            entry: 0,
            input: 1,
            slot_owner: Some(0),
        }]
    );
    assert_eq!(
        report.external_exits().collect::<Vec<_>>(),
        [(
            ExitSite {
                entry: 1,
                input: 1,
                slot_owner: None,
            },
            &point(0x8008)
        )]
    );
}

#[test]
fn a_safe_entry_cannot_hide_invalid_side_entries() {
    let image = Image::<Cpu>::new(&CODE)
        .with_literals(&WORDS)
        .prepare()
        .unwrap();
    assert!(matches!(
        image.verify_entries(&[], &ALL),
        Err(EntryErrors::Empty)
    ));
    let r1 = Location::General(point(0x8002).general_register(R::R1));
    let entries = [
        ImageEntry {
            point: point(0x8000),
            locations: &[r1],
            inputs: &[],
        },
        ImageEntry {
            point: point(0x8002),
            locations: &[r1],
            inputs: &[(r1, 0x8000)],
        },
        ImageEntry {
            point: point(0x8002),
            locations: &[r1],
            inputs: &[(r1, 0x8020)],
        },
        ImageEntry {
            point: point(0x8002),
            locations: &[r1],
            inputs: &[],
        },
        ImageEntry {
            point: point(0x8008),
            locations: &[],
            inputs: &[],
        },
    ];
    let EntryErrors::Failed(errors) = image.verify_entries(&entries, &ALL).unwrap_err() else {
        panic!("expected per-entry failures");
    };
    assert!(matches!(
        errors.as_slice(),
        [
            (
                1,
                ImageError::Write {
                    input: 2,
                    operand: 0,
                    part: ImagePart::Instruction(3),
                    address: 0x8000
                }
            ),
            (
                3,
                ImageError::Memory(Violation::Operand {
                    input: 2,
                    reason: Reason::Address(_),
                    ..
                })
            ),
            (
                4,
                ImageError::Analysis(AnalysisError::Flow(FlowError::MissingEntry))
            )
        ]
    ));
}

#[test]
fn rts_approval_requires_the_return_action_at_the_actual_slot() {
    use program_analysis::memory::{AllowedExit, CompletionError, ImageContract};
    use sh4::IndirectTarget::ProcedureRegister;
    let inv = Image::<Cpu>::new(&CODE[..2]).prepare().unwrap();
    let entry = [ImageEntry {
        point: point(0x8004),
        locations: &[],
        inputs: &[],
    }];
    let site = ExitSite {
        entry: 0,
        input: 1,
        slot_owner: Some(0),
    };
    let check = |exit| {
        inv.verify_complete(
            &entry,
            &ALL,
            &ImageContract {
                exits: &[(site, exit)],
                old_reads: &[],
            },
        )
    };
    check(AllowedExit::Return(ProcedureRegister)).unwrap();
    for wrong in [
        AllowedExit::Indirect(ProcedureRegister),
        AllowedExit::ExceptionReturn(ProcedureRegister),
    ] {
        assert!(matches!(check(wrong), Err(CompletionError::MissingExit(s)) if s == site));
    }
}
