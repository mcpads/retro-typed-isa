//! MC68000UM §§1, 3.1, 8.9 and M68000PRM pp. 4-128 through 4-130.
//! Accesses describe operand storage. Instruction fetches are outside this set.
use m68000::{AnalysisPoint, CodeLocation, Location, Mc68000, PrivilegeMode, Reference};
use typed_isa_core::{
    StaticSemantics,
    StorageRelation::{Disjoint, Overlapping, Same},
};

fn at(pc: u32) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(pc), PrivilegeMode::Supervisor)
}

#[test]
fn empty_mask_has_no_writeback_or_data_span_but_keeps_the_operand() {
    for op in [0x48e7u16, 0x4c9f, 0x48b9, 0x4cb9] {
        let bytes = [op.to_be_bytes(), [0, 0], [0, 0], [0x20, 0]].concat();
        let (_, f) = Mc68000::decode_with_semantics(&bytes, &at(0x1000)).unwrap();
        // The count is zero. program-analysis keeps this explicit operand
        // unsupported rather than silently approving an empty mask.
        assert!(
            f.location_accesses
                .iter()
                .any(|a| matches!(a.location,Location::Memory(m) if m.element_count==0))
        );
        assert!(!f.location_accesses.iter().any(|a| matches!(
            a.location,
            Location::AddressRegister(_)
        ) && a.kind
            == typed_isa_core::AccessKind::Write));
        assert!(f.static_references.is_empty(), "{op:04x}");
        assert_eq!(
            f.control_flow.fallthrough,
            Some(at(if op & 0x3f == 0x39 { 0x1008 } else { 0x1004 }))
        );
    }
}

#[test]
fn fixed_storage_projects_each_byte_and_references_keep_the_logical_start() {
    let operand = |op: u16, addr: u32| {
        let bytes = [op.to_be_bytes().as_slice(), addr.to_be_bytes().as_slice()].concat();
        let (_, f) = Mc68000::decode_with_semantics(&bytes, &at(0x1000)).unwrap();
        assert!(
            matches!(f.static_references[0].target, Reference::Memory{address,..} if address==addr)
        );
        f.location_accesses
            .into_iter()
            .map(|a| a.location)
            .find(|l| matches!(l, Location::Memory(_)))
            .unwrap()
    };
    // MOVE.L <abs>,D0 spans bus addresses fffffe, ffffff, 0, 1.
    let wide = operand(0x2039, 0x00ff_fffe);
    for (other, relation) in [
        (operand(0x2039, 0xffff_fffe), Same),
        (operand(0x3039, 0x1200_0000), Overlapping),
        (operand(0x1039, 0x0000_0001), Overlapping),
        (operand(0x3039, 0x3400_0002), Disjoint),
    ] {
        assert_eq!(Mc68000::storage_relation(&wide, &other), relation);
        assert_eq!(Mc68000::storage_relation(&other, &wide), relation);
    }
    // MOVE.W (0,PC),D0, with the extension word at $01000000.
    let (_, f) = Mc68000::decode_with_semantics(&[0x30, 0x3a, 0, 0], &at(0x00ff_fffe)).unwrap();
    let pc = f
        .location_accesses
        .iter()
        .find(|a| matches!(a.location, Location::Memory(_)))
        .unwrap();
    assert_eq!(
        Mc68000::storage_relation(&pc.location, &operand(0x3039, 0)),
        Same
    );
}
