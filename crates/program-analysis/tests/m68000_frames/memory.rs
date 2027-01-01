//! Independent bus and storage examples. The code starts at $1000,
//! entry A7 is $ff008000 and the RTS record occupies bus $8000..$8003.
use super::*;
use program_analysis::{
    ByteSpan,
    alignment::{Access, Error as AddressError},
    frames::{
        StackError, StackTarget,
        m68000::{MemoryError, MemoryPlacement, MemoryProof, verify_leaf_with_memory},
    },
    memory::{Policy, Reason, StorageWindow},
};
use typed_isa_core::AccessKind::{Read, Write};

const IDENTITY: &[StorageWindow] = &[StorageWindow {
    logical: ByteSpan::ALL,
    space: 0,
    offset: 0,
}];

fn span(first: u32, bytes: u32) -> ByteSpan {
    ByteSpan::new(first, bytes).unwrap()
}

fn placement(policy: Policy<'_>) -> MemoryPlacement<'_> {
    MemoryPlacement {
        sp: 0xff00_8000,
        area: span(0x7f00, 0x104),
        policy,
        windows: IDENTITY,
    }
}

fn check(words: &[u16], saved: &[R], map: MemoryPlacement<'_>) -> Result<MemoryProof, MemoryError> {
    verify_leaf_with_memory(&body(words), entry(M::Supervisor), &leaf(saved), &map)
}

#[test]
fn bus_permissions_distinguish_directions_and_operand_widths() {
    // A byte output surrounds a word input. High logical address bits
    // differ deliberately between the two writes to the same bus byte.
    let words = [
        0x13fc, 1, 0xaa00, 0x9001, 0x3039, 0xbb00, 0x5000, 0x13fc, 0, 0, 0x9001, RTS,
    ];
    let input = span(0x5000, 2);
    let output = span(0x9001, 1);
    let policy = Policy {
        readable: &[input],
        writable: &[output],
        protected: &[input],
    };
    let map = placement(policy);
    let proof = check(&words, &[reg(10)], map).unwrap();
    assert_eq!(proof.frame.peak, 0);
    assert_eq!(proof.frame.exits, [3]);
    assert_eq!(proof.stack.incoming, Some(span(0x8000, 4)));
    assert_eq!(proof.stack.returned_sp, 0xff00_8004);
    let write = Access {
        kind: Write,
        bytes: output,
    };
    assert_eq!(
        proof.accesses,
        [
            (0, write),
            (
                1,
                Access {
                    kind: Read,
                    bytes: input
                }
            ),
            (2, write)
        ]
    );
    assert!(matches!(
        check(&words, &[reg(0)], map),
        Err(MemoryError::Frame(Error::Path(PathError::Rejected(
            3,
            Violation::Preserve(0)
        ))))
    ));
    for (readable, writable, bad) in [
        (&[output][..], &[input][..], 0),
        (&[span(0x5000, 1), span(0x5001, 1)], &[output], 1),
        (&[input], &[span(0x9000, 1)], 0),
    ] {
        assert!(matches!(
            check(&words, &[], placement(Policy { readable, writable, ..policy })),
            Err(MemoryError::Access(i, Reason::Outside { .. })) if i == bad
        ));
    }
}

#[test]
fn signed_short_addresses_and_absolute_register_transfers() {
    // MOVE.L D0,$9002.W / MOVEA.W $9002.W,A2.
    let words = [0x21c0, 0x9002, 0x3478, 0x9002, RTS];
    let region = [span(0xff_9002, 4)];
    let map = placement(Policy {
        readable: &region,
        writable: &region,
        protected: &[],
    });
    let proof = check(&words, &[reg(0)], map).unwrap();
    assert_eq!(
        proof.accesses[0].1,
        Access {
            kind: Write,
            bytes: region[0]
        }
    );
    assert_eq!(
        proof.accesses[1].1,
        Access {
            kind: Read,
            bytes: span(0xff_9002, 2)
        }
    );
    assert!(matches!(
        check(&words, &[reg(10)], map),
        Err(MemoryError::Frame(Error::Path(PathError::Rejected(
            2,
            Violation::Preserve(0)
        ))))
    ));
    assert!(matches!(
        check(&[0x3e78, 0x9002, RTS], &[], map),
        Err(MemoryError::Frame(Error::Path(PathError::Rejected(
            0,
            Violation::Stack
        ))))
    ));
}

fn window(first: u32, bytes: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(first, bytes),
        space: 0,
        offset,
    }
}

#[test]
fn a_split_operand_must_miss_code_stack_and_write_protection_on_its_last_byte() {
    let region = [span(0x5000, 4)];
    let protected = [span(0x3000, 1)];
    let mut map = placement(Policy {
        readable: &region,
        writable: &region,
        protected: &protected,
    });
    let prefix = [
        window(0, 0x5000, 0),
        window(0x5000, 3, 0x5000),
        window(0x7f00, 0x104, 0x7f00),
    ];
    map.windows = &prefix;
    for op in [0x2039, 0x23c0] {
        // A saved D0 at $7ffc..$7fff and a four-byte incoming record.
        let words = [push(0), op, 0, 0x5000, pop(0), RTS];
        assert!(matches!(
            check(&words, &[], map),
            Err(MemoryError::Unmapped(1, 0x5003))
        ));
        for (physical, target) in [
            (0x1007, StackTarget::Code(1)),
            (0x7fff, StackTarget::Stack),
            (0x8003, StackTarget::Stack),
            (0x3000, StackTarget::Protected(0)),
        ] {
            let windows = [prefix[0], prefix[1], prefix[2], window(0x5003, 1, physical)];
            let result = check(
                &words,
                &[reg(0)],
                MemoryPlacement {
                    windows: &windows,
                    ..map
                },
            );
            if op == 0x2039 && physical == 0x3000 {
                assert_eq!(result.unwrap().stack.private, Some(span(0x7ffc, 4)));
            } else {
                assert!(
                    matches!(result, Err(MemoryError::Alias {
                    input: 1, address: 0x5003, other, target: owner,
                }) if owner == target && other == physical),
                    "{result:?}"
                );
            }
        }
    }
}

#[test]
fn an_unresolved_or_crossing_operand_cannot_use_a_broad_permission() {
    let all = [ByteSpan::ALL];
    let map = placement(Policy {
        readable: &all,
        writable: &all,
        protected: &[],
    });
    for (address, expected) in [
        (
            0x4001u32,
            AddressError::Misaligned {
                address: 0x4001,
                alignment: 2,
            },
        ),
        (0xff_fffe, AddressError::Overflow),
    ] {
        let words = [0x2039, (address >> 16) as u16, address as u16, RTS];
        assert!(matches!(
            check(&words, &[], map),
            Err(MemoryError::Access(0, Reason::Address(e))) if e == expected
        ));
    }
    for words in [
        &[0x3012, RTS][..],                   // (A2),D0
        &[0x33f9, 0, 0x5000, 0, 0x6000, RTS], // abs.l,abs.l
        &[0x33df, 0, 0x5000, RTS],            // (A7)+,abs.l
    ] {
        assert!(matches!(
            check(words, &[], map),
            Err(MemoryError::Frame(Error::Path(PathError::Rejected(
                0,
                Violation::Unsupported
            ))))
        ));
    }
    let short = MemoryPlacement {
        area: span(0x8000, 3),
        ..map
    };
    assert!(matches!(
        check(&[RTS], &[], short),
        Err(MemoryError::Stack(StackError::Outside { .. }))
    ));
}

#[test]
fn a_branch_cannot_hide_an_access_and_a_call_cannot_borrow_a_leaf_proof() {
    // BEQ.S over MOVE.W abs.l,D0.
    let words = [0x6706, 0x3039, 0, 0x5000, RTS];
    let map = placement(Policy::default());
    assert!(matches!(
        check(&words, &[], map),
        Err(MemoryError::Access(1, Reason::Outside { .. }))
    ));
    let calls = [Call {
        input: 0,
        target: P::new(Pc::new(0x2000), M::Supervisor),
        preserves: &[],
        returns: (),
    }];
    let code = body(&[0x4eb9, 0, 0x2000, RTS]);
    let contract = Contract {
        calls: &calls,
        ..leaf(&[])
    };
    let at = entry(M::Supervisor);
    assert!(verify(&code, at, &contract).is_ok());
    assert!(matches!(
        verify_leaf_with_memory(&code, at, &contract, &map),
        Err(MemoryError::Calls)
    ));
    assert!(matches!(
        verify_leaf_with_memory(&code, at, &leaf(&[]), &map),
        Err(MemoryError::Frame(Error::Path(PathError::Rejected(
            0,
            Violation::Call
        ))))
    ));
}
