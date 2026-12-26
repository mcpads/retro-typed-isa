// Hudson HuC6280 Software Manual S8-30 and S8-60.
// BRK forces B=1 in the stacked copy. PHP pushes P.
use huc6280::{AnalysisPoint, HuC6280, Location, StatusLocation::*, TState};
use typed_isa_core::{
    AccessKind::{Read, Write},
    StaticSemantics,
};
#[test]
fn brk_stacks_a_literal_break_bit_but_php_reads_status() {
    for t in [TState::Clear, TState::Set, TState::Unknown] {
        let at = AnalysisPoint::new(0xffff, t);
        for (opcode, expected) in [(0, 0xefu8), (8, 0xff)] {
            let (_, f) = HuC6280::decode_with_semantics(&[opcode], &at).unwrap();
            let masks = |kind| {
                f.location_accesses
                    .iter()
                    .filter(|a| a.kind == kind)
                    .fold(0u8, |bits, a| {
                        bits | match a.location {
                            Location::Status(s) => match s {
                                Negative => 128,
                                Overflow => 64,
                                MemoryOperation => 32,
                                Break => 16,
                                Decimal => 8,
                                InterruptDisable => 4,
                                Zero => 2,
                                Carry => 1,
                            },
                            _ => 0,
                        }
                    })
            };
            assert_eq!(masks(Read), expected, "{opcode:02x} {t:?}");
            assert_eq!(masks(Write), if opcode == 0 { 0x3c } else { 0x20 });
        }
    }
}
