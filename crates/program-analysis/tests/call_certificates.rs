//! The numbers are observations on the listing in verification/call-certificates.md.
//! Only the producer round trip obtains proposed bounds from the solver.
#![cfg(feature = "z80-core")]
use program_analysis::{
    ByteSpan,
    frames::{
        Call, CallCertificate, CallCertificateError as Bad, CallError, Contract, StackClaim,
        verify_calls,
        z80::{Routine, certify},
    },
    memory::StorageWindow,
};
use z80::{ByteRegister::A, Instruction as I, StackRegister::Bc};

fn parent(second: u16, require: bool) -> Routine {
    let regs = &[A];
    let calls = [
        Call {
            input: 3,
            target: second,
            returns: (),
            preserves: if require { regs } else { &[] },
        },
        Call {
            input: 1,
            target: 0x2000,
            returns: (),
            preserves: &[],
        },
    ];
    certify(
        &[
            (0, I::Push(Bc)),
            (1, I::Call(0x2000)),
            (4, I::Pop(Bc)),
            (5, I::Call(second)),
            (8, I::Ret),
        ],
        0,
        &Contract {
            preserves: &[],
            returns: (),
            alignment: 2,
            calls: &calls,
        },
    )
    .unwrap()
}

fn leaf(at: u16, alignment: u32) -> Routine {
    certify(
        &[
            (at, I::Push(Bc)),
            (at + 1, I::Push(Bc)),
            (at + 2, I::Pop(Bc)),
            (at + 3, I::Pop(Bc)),
            (at + 4, I::Ret),
        ],
        at,
        &Contract {
            returns: (),
            preserves: &[],
            alignment,
            calls: &[],
        },
    )
    .unwrap()
}

fn proposal(items: &[(u32, usize)]) -> CallCertificate {
    CallCertificate {
        claims: items
            .iter()
            .map(|&(peak, rank)| StackClaim { peak, rank })
            .collect(),
    }
}

#[test]
fn original_sites_determine_the_peak_and_the_critical_chain() {
    let list = [parent(0x2000, false), leaf(0x2000, 2)];
    let valid = proposal(&[(8, 42), (4, 7)]);
    let checked = valid.check(&list).unwrap();
    assert_eq!(checked.peak(0), Some(8));
    assert_eq!(checked.peak(1), Some(4));
    let chain = checked.chain(0).unwrap();
    assert_eq!(chain.len(), 1);
    let edge = chain[0];
    assert_eq!(
        (edge.input, edge.depth, edge.record, edge.callee),
        (1, 2, 2, 1)
    );
    assert!(matches!(proposal(&[(6,42),(4,7)]).check(&list),Err(Bad::TooSmall(s)) if s==edge));
    assert!(matches!(
        proposal(&[(10, 42), (4, 7)]).check(&list),
        Err(Bad::Peak(0))
    ));
    assert!(matches!(
        proposal(&[(9, 42), (5, 7)]).check(&list),
        Err(Bad::Peak(1))
    ));
    assert!(matches!(proposal(&[(8,42),(4,42)]).check(&list),Err(Bad::Rank(s)) if s==edge));
    assert!(matches!(
        proposal(&[(8, 42)]).check(&list),
        Err(Bad::Shape { .. })
    ));
    assert!(matches!(
        proposal(&[(8, 42), (4, 7), (0, 1)]).check(&list),
        Err(Bad::Shape { .. })
    ));
    assert!(matches!(
        valid.check(&[parent(0x2000, false), leaf(1, 2)]),
        Err(Bad::Calls(CallError::Layout(_)))
    ));
}

#[test]
fn every_edge_including_a_smaller_sibling_must_be_justified() {
    let valid = proposal(&[(8, 2), (4, 1), (4, 0)]);
    let list = |align, expect| [parent(0x3000, expect), leaf(0x2000, 2), leaf(0x3000, align)];
    valid.check(&list(2, false)).unwrap();
    assert!(
        matches!(valid.check(&list(4,false)),Err(Bad::Calls(CallError::Alignment(s))) if s.input==3)
    );
    assert!(
        matches!(valid.check(&list(2,true)),Err(Bad::Calls(CallError::Contract(s))) if s.input==3)
    );
    assert!(matches!(
        valid.check(&[parent(0x3000, false), leaf(0x2000, 2), leaf(0x4000, 2)]),
        Err(Bad::Calls(CallError::Missing { input: 3, .. }))
    ));
    let mut forged = valid;
    forged.claims[2].rank = 2;
    assert!(matches!(forged.check(&list(2,false)),Err(Bad::Rank(s)) if s.input==3));
}

#[test]
fn emitted_certificate_preserves_inventory_order_and_reconstructs_storage_checks() {
    let list = [leaf(0x2000, 2), parent(0x2000, false)];
    let claims = verify_calls(&list).unwrap().certificate();
    let checked = claims.check(&list).unwrap();
    assert_eq!(checked.peak(1), Some(8));
    assert!(
        claims
            .check(&[parent(0x2000, false), leaf(0x2000, 2)])
            .is_err()
    );
    let area = ByteSpan::new(0x8000, 10).unwrap();
    for (offset, ok) in [(0x8000, true), (0x2000, false)] {
        let map = |start, n, offset| StorageWindow {
            logical: ByteSpan::new(start, n).unwrap(),
            space: 0,
            offset,
        };
        let windows = [
            map(0, 9, 0),
            map(0x2000, 5, 0x2000),
            map(0x8000, 10, offset),
        ];
        assert_eq!(
            checked
                .verify_storage(1, 0x8008, area, &[], &windows)
                .is_ok(),
            ok
        );
    }
}

#[test]
fn cycles_and_empty_inventories_have_no_accepted_claims() {
    let empty: [Routine; 0] = [];
    assert!(matches!(
        proposal(&[]).check(&empty),
        Err(Bad::Calls(CallError::Empty))
    ));
    // Local certification excludes a direct call into the same listing.
    // Use two separately valid bodies that call one another.
    let back = certify(
        &[(0x3000, I::Call(0)), (0x3003, I::Ret)],
        0x3000,
        &Contract {
            alignment: 2,
            returns: (),
            preserves: &[],
            calls: &[Call {
                input: 0,
                target: 0,
                returns: (),
                preserves: &[],
            }],
        },
    )
    .unwrap();
    let list = [parent(0x3000, false), leaf(0x2000, 2), back];
    assert!(
        matches!(proposal(&[(8,99),(4,0),(2,1)]).check(&list),Err(Bad::Rank(s)) if s.caller==2 && s.callee==0)
    );
}
