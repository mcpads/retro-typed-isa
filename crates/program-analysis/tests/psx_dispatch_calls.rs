//! IDT R30xx Appendix A. A JAL writes PC+8, uses a delay slot and
//! establishes a return route that does not exist on direct dispatch.
use program_analysis::{
    ByteSpan,
    calls::{Contract, storage::StackPlacement},
    dispatch::{Arm, ArmContract, ArmError, PsxCallError, PsxCalls, PsxPathError, PsxTable},
    memory::{MappedError, Policy, StorageTarget, StorageWindow},
};
use psx_r3000a::{Instruction, Location, Location::Gpr, Register as R, decode_word};

const RET: u32 = 0x03e0_0008;
const WINDOWS: &[StorageWindow] = &[StorageWindow {
    logical: ByteSpan::ALL,
    space: 0,
    offset: 0,
}];
const PREFIX: [u32; 8] = [
    0x2c88_0002,
    0x1100_001e,
    0,
    0x0004_4080,
    0x8d09_0100,
    0,
    0x0120_0008,
    0,
];

fn code(base: u32, words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &w)| {
            let pc = base + (i as u32) * 4;
            (pc, decode_word(w, pc).unwrap())
        })
        .collect()
}

fn span(start: u32, n: u32) -> ByteSpan {
    ByteSpan::new(start, n).unwrap()
}

fn check(
    prefix: [u32; 8],
    rows: [u32; 2],
    entry: &[(R, u32)],
    windows: &[StorageWindow],
    protected: &[ByteSpan],
    requires: &[(Location, std::ops::RangeInclusive<u32>)],
) -> Result<PsxCalls, PsxCallError> {
    // A call returns to 80. The delay between the load and JR kills t2,
    // so this caller has no demand for the incoming t2 in the callee.
    let root = code(
        64,
        &[
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0050,
            0,
            0x8fbf_0004,
            0x340a_0000,
            RET,
            0x27bd_0008,
        ],
    );
    let arms = [
        Arm {
            entry: 320,
            code: &code(320, &[RET, 0]),
            contract: Contract::default(),
        },
        Arm {
            entry: 64,
            code: &root,
            contract: Contract {
                requires,
                ..Default::default()
            },
        },
        Arm {
            entry: 128,
            code: &code(128, &[RET, 0]),
            contract: Contract::default(),
        },
    ];
    let table = PsxTable {
        code: &code(0, &prefix),
        base: 256,
        bytes: &rows.map(u32::to_le_bytes).concat(),
        expected: &rows,
        fallback: 128,
    };
    table.verify_calls(
        entry,
        &arms,
        &ArmContract {
            alignment: 8,
            stack_limit: 8,
            placement: StackPlacement {
                sp: 0x8000,
                allocation: span(0x7ff8, 8),
                windows,
                protected,
            },
            preserves: &[],
            returns: &[],
            memory: Policy {
                readable: &[span(256, 8)],
                writable: &[span(0x8004, 4)],
                protected: &[],
            },
        },
    )
}

#[test]
fn a_callee_can_also_return_directly_to_the_dispatch_caller() {
    for (rows, direct) in [([64, 320], true), ([64, 64], false)] {
        let result = check(PREFIX, rows, &[], WINDOWS, &[], &[]).unwrap();
        let graph = result.paths();
        assert_eq!(graph.successors(72).unwrap(), &[76]);
        assert_eq!(graph.successors(76).unwrap(), &[320]);
        assert_eq!(graph.successors(324).unwrap(), &[80]);
        assert_eq!(graph.returns_to_caller(324), Some(direct));
        assert_eq!(graph.returns_to_caller(320), Some(false));
        assert_eq!(graph.returns_to_caller(132), Some(true));
        assert_eq!(graph.returns_to_caller(92), Some(true));
        assert_eq!(graph.returns_to_caller(96), None);
        assert!(graph.live_in(R::T2, false).is_empty());
        let live = graph.live_in(R::T2, true);
        assert_eq!(live.contains(&320), direct);
        assert_eq!(live.contains(&324), direct);
        assert!(!live.contains(&80));
        assert!(live.contains(&88));
        assert_eq!(result.arms().peak(), 8);
    }
}

#[test]
fn duplicated_target_must_satisfy_the_second_row_too() {
    let verify = |r| check(PREFIX, [64; 2], &[], WINDOWS, &[], &[(Gpr(R::A0), r)]);
    verify(0..=1).unwrap();
    assert!(matches!(
        verify(0..=0),
        Err(PsxCallError::Arms(ArmError::Argument {
            entry: 64,
            route: 1,
            location: Gpr(R::A0)
        }))
    ));
}

#[test]
fn dispatch_inputs_cannot_replace_architectural_or_control_state() {
    for reg in [R::ZERO, R::SP, R::RA, R::A0] {
        let check = check(PREFIX, [64; 2], &[(reg, 1)], WINDOWS, &[], &[]);
        assert!(matches!(check,Err(PsxCallError::Path(PsxPathError::Input(r))) if r==reg));
    }
    assert!(matches!(
        check(
            PREFIX,
            [64; 2],
            &[(R::T2, 1), (R::T2, 1)],
            WINDOWS,
            &[],
            &[]
        ),
        Err(PsxCallError::Path(PsxPathError::Input(R::T2)))
    ));
}

#[test]
fn placement_protection_applies_to_the_last_byte_of_a_guard_slot_store() {
    let mut prefix = PREFIX;
    prefix[2] = 0xafb0_0004; // SW s0,4(sp)
    let verify = |offset| {
        check(
            prefix,
            [64; 2],
            &[],
            &[
                StorageWindow {
                    logical: span(0, 0x8008),
                    space: 0,
                    offset: 0,
                },
                StorageWindow {
                    logical: span(0x10000, 1),
                    space: 0,
                    offset,
                },
            ],
            &[span(0x10000, 1)],
            &[],
        )
    };
    verify(0x8008).unwrap();
    assert!(matches!(
        verify(0x8007),
        Err(PsxCallError::Path(PsxPathError::Mapped(
            MappedError::Alias {
                input: 2,
                address: 0x8007,
                alias: 0x10000,
                target: StorageTarget::Protected(0),
                ..
            }
        )))
    ));
}
