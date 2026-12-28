//! Zilog UM008011-0816, BIT pp. 243–250 and I/O pp. 295–316.
//! https://www.zilog.com/docs/z80/um0080.pdf#page=257
//! https://www.zilog.com/docs/z80/um0080.pdf#page=309
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    StaticSemantics, StorageRelation,
};
use z80::{Flag, Instruction as I, Location, PortAddress, Z80};

fn port(i: I, dir: AccessKind) -> Location {
    let facts = Z80::semantics(&i, &0).unwrap();
    let mut ports = facts
        .location_accesses
        .iter()
        .filter(|a| matches!(a.location, Location::Port(_)));
    let a = ports.next().unwrap();
    assert_eq!(a.kind, dir);
    assert!(ports.next().is_none());
    a.location
}

#[test]
fn block_outputs_are_addressed_after_decrement() {
    use z80::ByteOperand::*;
    let entry = Location::Port(PortAddress::Bc);
    for r in [B, C, D, E, H, L, A] {
        assert_eq!(port(I::InRC(r), Read), entry);
        assert_eq!(port(I::OutCR(r), Write), entry);
    }
    for i in [I::Ini, I::Ind, I::Inir, I::Indr] {
        assert_eq!(port(i, Read), entry);
    }
    for i in [I::Outi, I::Outd, I::Otir, I::Otdr] {
        let after = port(i, Write);
        assert_ne!(after, entry);
        assert_ne!(Z80::storage_relation(&after, &entry), StorageRelation::Same);
    }
}

#[test]
fn immediate_port_low_bytes_are_fixed() {
    for x in 0..=255 {
        let a = port(I::InAPort(x), Read);
        assert_eq!(
            a,
            Location::Port(PortAddress::AccumulatorHighImmediateLow(x))
        );
        assert_eq!(a, port(I::OutPortA(x), Write));
        for y in 0..=255 {
            let b = Location::Port(PortAddress::AccumulatorHighImmediateLow(y));
            let expected = if x == y {
                StorageRelation::Same
            } else {
                StorageRelation::Disjoint
            };
            assert_eq!(Z80::storage_relation(&a, &b), expected);
        }
    }
}

#[test]
fn bit_tests_only_depend_on_the_selected_operand() {
    use z80::{
        ByteOperand::*,
        IndexRegister::{Ix, Iy},
    };
    let mut carry = 0;
    let mut check = |i| {
        let facts = Z80::semantics(&i, &0).unwrap();
        assert!(
            facts
                .location_accesses
                .iter()
                .any(|a| a.kind == Write && a.location == Location::Flag(Flag::Zero))
        );
        carry += facts
            .location_accesses
            .iter()
            .filter(|a| a.location == Location::Flag(Flag::Carry))
            .count();
    };
    for b in 0..8 {
        for r in [B, C, D, E, H, L, IndirectHl, A] {
            check(I::Bit(b, r));
        }
        for d in i8::MIN..=i8::MAX {
            check(I::BitIxDisp(b, Ix, d));
            check(I::BitIxDisp(b, Iy, d));
        }
    }
    assert_eq!(carry, 0);
}

#[test]
fn logical_address_lines_for_each_transfer() {
    let Location::Port(out) = port(I::Outi, Write) else {
        unreachable!()
    };
    assert_eq!(out, PortAddress::DecrementedBHighCLow);
    for i in [I::Outd, I::Otir, I::Otdr] {
        assert_eq!(port(i, Write), Location::Port(out));
    }
    // Vary the complete 16-bit address. The output operation subtracts
    // 256 from the port, including $00xx -> $FFxx, leaving C unchanged.
    for bc in 0..=u16::MAX {
        let [b, c] = bc.to_be_bytes();
        for a in [0, 0xa5, 255] {
            assert_eq!(PortAddress::Bc.resolve(a, bc), bc);
            assert_eq!(out.resolve(a, bc), bc.wrapping_sub(256));
        }
        let imm = PortAddress::AccumulatorHighImmediateLow(c);
        assert_eq!(imm.resolve(b, !bc), bc);
        for dynamic in [PortAddress::Bc, out] {
            let (l, r) = (Location::Port(dynamic), Location::Port(imm));
            assert_eq!(Z80::storage_relation(&l, &r), StorageRelation::Unknown);
            assert_eq!(Z80::storage_relation(&r, &l), StorageRelation::Unknown);
        }
    }
}

// UM008011 marks C unaffected here. The documented discrepancy in
// The Undocumented Z80 Documented §4.3 makes preserving a known C unsafe.
#[test]
fn block_io_cannot_guarantee_carry_preservation() {
    for i in [
        I::Ini,
        I::Ind,
        I::Inir,
        I::Indr,
        I::Outi,
        I::Outd,
        I::Otir,
        I::Otdr,
    ] {
        let facts = Z80::semantics(&i, &0).unwrap();
        assert!(
            facts
                .location_accesses
                .iter()
                .any(|a| a.kind == Write && a.location == Location::Flag(Flag::Carry))
        );
    }
}
