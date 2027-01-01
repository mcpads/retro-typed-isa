//! Nonwrapping byte sets for independent SP-relative reservations. A
//! caller owns the incoming area. A callee can use only the named bytes.
#![cfg(feature = "psx-r3000a-core")]
use program_analysis::{
    ByteSpan,
    calls::{
        Contract, Function, Permit, Proof,
        limits::{Boundary, LimitError},
        storage::{PlacementError as E, StackPlacement, StackTarget},
        verify_psx, verify_psx_with_words,
    },
    memory::{StorageError, StorageWindow},
};
use psx_r3000a::{Instruction, Location::Gpr, Register, decode_word};

fn code(at: u32, words: &[u32]) -> Vec<(u32, Instruction)> {
    (at..)
        .step_by(4)
        .zip(words)
        .map(|(pc, &op)| (pc, decode_word(op, pc).unwrap()))
        .collect()
}

fn span(first: u32, n: u32) -> ByteSpan {
    ByteSpan::new(first, n).unwrap()
}

fn window(first: u32, n: u32, space: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(first, n),
        space,
        offset,
    }
}

fn proof() -> Proof {
    let main = code(
        0x100,
        &[
            0xafb0_0010,
            0xafb1_0020, // caller's output slots at +16 and +32
            0x27bd_fff0,
            0xafbf_000c, // reserve 16 / save ra
            0x0c00_0200,
            0, // JAL $800 / NOP
            0x8fbf_000c,
            0x27bd_0010, // restore ra and SP
            0x03e0_0008,
            0,
        ],
    );
    let detached = code(0x200, &[0x03e0_0008, 0]);
    let contract = Contract {
        stack_arguments: 8,
        saves: &[(32, Gpr(Register::S1)), (16, Gpr(Register::S0))],
        ..Default::default()
    };
    verify_psx_with_words(
        &[
            Function::external(0x800, Contract::default()),
            Function::new(0x200, &detached, Contract::default()),
            Function::new(0x100, &main, contract),
        ],
        8,
        &[(0x300, [0; 4])],
        &[0x400],
        |_| Permit::Reject,
    )
    .unwrap()
    .graph
}

const BUDGET: &[(Boundary, u32)] = &[(Boundary::External(0x800), 24)];

fn windows() -> [StorageWindow; 8] {
    [
        window(0x100, 40, 0, 0),
        window(0x200, 8, 0, 40),
        window(0x300, 4, 0, 48),
        window(0x400, 4, 0, 52),
        // Only the exact argument bytes and two output words are backed.
        window(0x2000, 8, 0, 56),
        window(0x2010, 4, 0, 64),
        window(0x2020, 4, 0, 68),
        window(0x1fd8, 40, 1, 0),
    ]
}

fn placement(windows: &[StorageWindow]) -> StackPlacement<'_> {
    StackPlacement {
        sp: 0x2000,
        allocation: span(0x1fd8, 76),
        windows,
        protected: &[],
    }
}

#[test]
fn only_the_root_shape_is_needed_and_saves_leave_real_holes() {
    let proof = proof();
    let windows = windows();
    let place = placement(&windows);
    let checked = proof
        .verify_stack_storage(0x100, 40, BUDGET, place)
        .unwrap();
    assert_eq!(checked.report.peak(), 40);
    let mut candidate = checked.report.certificate();
    assert_eq!(
        candidate
            .check_storage(&proof, 0x100, 40, BUDGET, place)
            .unwrap(),
        checked
    );
    candidate.peaks.insert(0x100, 39);
    assert!(matches!(
        candidate.check_storage(&proof, 0x100, 40, BUDGET, place),
        Err(E::Limit(LimitError::WrongPeak {
            entry: 0x100,
            claimed: 39,
            required: 40
        }))
    ));
    assert_eq!(checked.private, Some(span(0x1fd8, 40)));
    assert_eq!(checked.arguments, Some(span(0x2000, 8)));
    assert_eq!(checked.saves, [span(0x2010, 4), span(0x2020, 4)]);
    assert_eq!(
        proof.verify_stack_storage(0x100, 39, BUDGET, place),
        Err(E::Limit(LimitError::Exceeded {
            peak: 40,
            limit: 39
        }))
    );
    let no_stack = StackPlacement {
        sp: 0,
        windows: &windows[..4],
        ..place
    };
    let empty = proof.verify_stack_storage(0x200, 0, &[], no_stack).unwrap();
    assert_eq!((empty.private, empty.arguments), (None, None));
    assert!(empty.saves.is_empty());
    assert_eq!(
        proof.verify_stack_storage(0x100, 40, BUDGET, no_stack),
        Err(E::Range)
    );
    assert_eq!(
        proof.verify_stack_storage(0x200, 0, &[], StackPlacement { sp: 4, ..no_stack }),
        Err(E::Alignment {
            sp: 4,
            alignment: 8
        })
    );
}

#[test]
fn a_single_mirrored_byte_of_any_fixed_item_or_reserved_word_blocks_placement() {
    let proof = proof();
    for (idx, last, target) in [
        (0, 0x127, StackTarget::Instruction(0x124)),
        (1, 0x207, StackTarget::Instruction(0x204)),
        (2, 0x303, StackTarget::Literal(0x300)),
        (3, 0x403, StackTarget::Word(0x400)),
        (4, 0x2007, StackTarget::Stack),
        (5, 0x2013, StackTarget::Stack),
        (6, 0x2023, StackTarget::Stack),
    ] {
        let mut windows = windows();
        let w = windows[idx];
        windows[7] = window(0x1fd8, 40, 0, w.offset + (last - w.logical.first()));
        // Put the stack at the last byte of this interval. Any following
        // fixed interval will sort later than this first conflict.
        let result = proof.verify_stack_storage(0x100, 40, BUDGET, placement(&windows));
        let E::Alias {
            address,
            other,
            target: found,
        } = result.unwrap_err()
        else {
            panic!("expected collision")
        };
        assert_eq!(found, target);
        assert!(
            (address, other) == (0x1fd8, last)
                || (target == StackTarget::Stack && (address, other) == (last, 0x1fd8))
        );
    }
}

#[test]
fn require_the_last_byte_without_adding_padding_to_the_top_of_the_domain() {
    let proof = proof();
    let mut windows = windows();
    windows[6] = window(0x2020, 3, 0, 68);
    assert_eq!(
        proof.verify_stack_storage(0x100, 40, BUDGET, placement(&windows)),
        Err(E::Storage(StorageError::Unmapped(0x2023)))
    );
    let place = StackPlacement {
        allocation: span(0x1fd8, 75),
        ..placement(&windows)
    };
    assert_eq!(
        proof.verify_stack_storage(0x100, 40, BUDGET, place),
        Err(E::Outside {
            bytes: span(0x2020, 4)
        })
    );
    let map = &[StorageWindow {
        logical: ByteSpan::ALL,
        space: 0,
        offset: 0,
    }];
    let high = StackPlacement {
        sp: 0xffff_fff8,
        allocation: ByteSpan::ALL,
        windows: map,
        protected: &[],
    };
    assert_eq!(
        proof.verify_stack_storage(0x100, 40, BUDGET, high),
        Err(E::Range)
    );
    let leaf = code(0x100, &[0x03e0_0008, 0]);
    let f = |n| {
        Function::new(
            0x100,
            &leaf,
            Contract {
                stack_arguments: n,
                ..Default::default()
            },
        )
    };
    let check = |n| {
        verify_psx(&[f(n)], 8, |_| false)
            .unwrap()
            .verify_stack_storage(0x100, 0, &[], high)
    };
    assert_eq!(check(8).unwrap().arguments, Some(span(0xffff_fff8, 8)));
    assert_eq!(check(12), Err(E::Range));
}

#[test]
fn check_the_entire_inventory_and_the_protected_mirror() {
    let proof = proof();
    let mut windows = windows().to_vec();
    windows.push(window(0x6000, 4, 1, 39));
    let protected = [span(0x400, 4), span(0x6000, 4)];
    let check = |map: &[StorageWindow]| {
        proof.verify_stack_storage(
            0x100,
            40,
            BUDGET,
            StackPlacement {
                protected: &protected,
                ..placement(map)
            },
        )
    };
    assert_eq!(
        check(&windows),
        Err(E::Alias {
            address: 0x1fff,
            other: 0x6000,
            target: StackTarget::Protected(1)
        })
    );
    windows[8].offset = 40;
    check(&windows).unwrap();
    // Different logical ranges for the writable word and the literal.
    windows[3].offset = 51;
    assert!(matches!(
        check(&windows),
        Err(E::Storage(StorageError::Overlap {
            first: 0x303,
            second: 0x400
        }))
    ));
}
