//! IDT R30xx Reference, LWL, LWR, SWL and SWR. Byte selection follows the
//! little-endian tables in PSX-SPX, CPU Specifications, Unaligned Load/Store.

use psx_r3000a::{
    Instruction as I, Location as L, MemoryLocation, PsxR3000A as P, Reference, Register as R,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ReferenceKind, StaticSemantics, StorageRelation as Relation,
};

fn memory(i: &I) -> MemoryLocation {
    P::semantics(i, &0)
        .unwrap()
        .location_accesses
        .iter()
        .find_map(|access| match access.location {
            L::Memory(m) => Some(m),
            _ => None,
        })
        .unwrap()
}

#[test]
fn left_and_right_transfer_only_the_selected_lanes_of_one_word() {
    let base = R::ZERO;
    let rt = R::T0;
    // At the final word of the address space. The offset is signed.
    for (offset, left, right) in [
        (-4, (0xffff_fffc, 1), (0xffff_fffc, 4)),
        (-3, (0xffff_fffc, 2), (0xffff_fffd, 3)),
        (-2, (0xffff_fffc, 3), (0xffff_fffe, 2)),
        (-1, (0xffff_fffc, 4), (0xffff_ffff, 1)),
    ] {
        for (op, (address, byte_len), kind) in [
            (I::Lwl { rt, base, offset }, left, ReferenceKind::Read),
            (I::Lwr { rt, base, offset }, right, ReferenceKind::Read),
            (I::Swl { rt, base, offset }, left, ReferenceKind::Write),
            (I::Swr { rt, base, offset }, right, ReferenceKind::Write),
        ] {
            let facts = P::semantics(&op, &0).unwrap();
            let [reference] = facts.static_references.as_slice() else {
                panic!("{op:?}")
            };
            assert_eq!(reference.target, Reference { address, byte_len });
            assert_eq!(reference.target, memory(&op).resolve(123));
            assert_eq!(reference.kind, kind);
            let accesses = facts.location_accesses;
            let memory_ops = accesses
                .iter()
                .filter(|a| matches!(a.location, L::Memory(_)))
                .map(|a| a.kind)
                .collect::<Vec<_>>();
            let load = kind == ReferenceKind::Read;
            assert_eq!(
                memory_ops,
                [if load {
                    AccessKind::Read
                } else {
                    AccessKind::Write
                }]
            );
            assert_eq!(
                accesses
                    .iter()
                    .any(|a| a.kind == AccessKind::Read && a.location == L::Gpr(rt)),
                !load || byte_len != 4
            );
        }
    }
}

#[test]
fn symbolically_different_offsets_can_alias_or_select_disjoint_lanes() {
    let rt = R::T1;
    let left = |base, offset| I::Swl { rt, base, offset };
    let right = |base, offset| I::Lwr { rt, base, offset };
    let byte = |base, offset| I::Sb { rt, base, offset };
    let word = |base, offset| I::Lw { rt, base, offset };
    let check = |a: I, b: I, expected| {
        let (a, b) = (L::Memory(memory(&a)), L::Memory(memory(&b)));
        assert_eq!(P::storage_relation(&a, &b), expected);
        assert_eq!(P::storage_relation(&b, &a), expected);
    };
    use Relation::*;
    check(left(R::ZERO, 3), byte(R::ZERO, 0), Overlapping);
    check(left(R::ZERO, 3), word(R::ZERO, 0), Same);
    check(left(R::ZERO, 0), byte(R::ZERO, 0), Same);
    check(right(R::ZERO, -1), byte(R::ZERO, 0), Disjoint);
    check(left(R::ZERO, 1), right(R::ZERO, 2), Disjoint);
    check(left(R::A0, 3), byte(R::A0, 0), Unknown);
    check(left(R::A0, 3), byte(R::A0, 4), Disjoint);
    check(left(R::A0, 3), right(R::A0, 3), Overlapping);
    check(left(R::A0, 3), right(R::A0, 4), Disjoint);
    check(left(R::A0, 3), right(R::A1, 4), Unknown);
}

#[test]
fn register_relative_merges_use_the_effective_address_after_modular_addition() {
    let i = I::Lwl {
        rt: R::T0,
        base: R::A0,
        offset: 2,
    };
    let facts = P::semantics(&i, &0).unwrap();
    assert!(facts.static_references.is_empty());
    assert!(
        facts
            .location_accesses
            .iter()
            .any(|a| a.kind == AccessKind::Read
                && a.location == L::Gpr(R::T0)
                && a.occurrence == AccessOccurrence::Conditional)
    );
    assert_eq!(
        memory(&i).resolve(u32::MAX),
        Reference {
            address: 0,
            byte_len: 2
        }
    );
    assert_eq!(
        memory(&I::Swr {
            rt: R::T0,
            base: R::A0,
            offset: -2
        })
        .resolve(0),
        Reference {
            address: 0xffff_fffe,
            byte_len: 2
        }
    );
}
