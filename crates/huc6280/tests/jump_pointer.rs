//! Hudson Soft HuC6280 Software Manual S8-51, JMP (operation i–iii).
//! Only the third form adds X before fetching the two pointer bytes.
use huc6280::{
    AnalysisPoint, HuC6280, IndexRegister, Location, MemoryAddress, RegisterLocation, TState,
};
use typed_isa_core::{AccessKind::Read, AccessOccurrence::Always, StaticSemantics};

#[test]
fn indexed_indirect_jump_reads_x_before_fetching_the_pointer() {
    let at = AnalysisPoint::new(0x4000, TState::Clear);
    for op in [0x4c, 0x6c, 0x7c] {
        for base in [0_u16, 0xff, 0x7fff, 0xffff] {
            let [lo, hi] = base.to_le_bytes();
            let (_, f) = HuC6280::decode_with_semantics(&[op, lo, hi], &at).unwrap();
            let index = (op == 0x7c).then_some(IndexRegister::X);
            let x = Location::Register(RegisterLocation::X);
            let inputs = f
                .location_accesses
                .iter()
                .filter(|a| a.location == x)
                .map(|a| (a.kind, a.occurrence))
                .collect::<Vec<_>>();
            assert_eq!(inputs, index.map(|_| (Read, Always)).as_slice(), "{op:02X}");
            let reads = f
                .location_accesses
                .iter()
                .filter_map(|a| match a.location {
                    Location::Memory(m) => Some((m.address, m.byte_len, a.kind, a.occurrence)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let pointer = MemoryAddress::Absolute { base, index };
            assert_eq!(
                reads,
                (op != 0x4c)
                    .then_some((pointer, 2, Read, Always))
                    .as_slice()
            );
            assert_eq!(f.static_references.len(), usize::from(op == 0x6c));
        }
    }
}
