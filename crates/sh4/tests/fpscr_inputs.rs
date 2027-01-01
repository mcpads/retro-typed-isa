//! SH-4 Software Manual REJ09B0318-0600, §§6.3.2, 6.4, 9.26–9.29, 9.35.
//! https://www.renesas.com/en/document/mas/sh-4-software-manual#page=148
use sh4::{
    AnalysisPoint, FloatBank, FpscrField, GeneralRegisterBank, Location, Sh4Pr0Sz0, Sh4Pr1Sz0,
};
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics, StorageRelation};

fn inputs(word: u16, double: bool) -> Vec<Location> {
    let g = GeneralRegisterBank::Primary;
    let f = FloatBank::Primary;
    let bytes = word.to_le_bytes();
    let (_, facts) = if double {
        Sh4Pr1Sz0::decode_with_semantics(&bytes, &AnalysisPoint::for_profile::<Sh4Pr1Sz0>(0, g, f))
            .unwrap()
    } else {
        Sh4Pr0Sz0::decode_with_semantics(&bytes, &AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0, g, f))
            .unwrap()
    };
    facts
        .location_accesses
        .into_iter()
        .filter_map(|a| {
            if a.kind != AccessKind::Read || a.occurrence != AccessOccurrence::Always {
                return None;
            }
            match a.location {
                // Neither status output nor profile or bank selection supplies RM or DN.
                Location::FpscrField(
                    FpscrField::Cause
                    | FpscrField::Flag
                    | FpscrField::RegisterBank
                    | FpscrField::TransferSize
                    | FpscrField::Precision,
                ) => None,
                other
                    if Sh4Pr0Sz0::storage_relation(&other, &Location::Fpscr)
                        == StorageRelation::Overlapping =>
                {
                    Some(other)
                }
                _ => None,
            }
        })
        .collect()
}

#[test]
fn rounding_and_denormal_controls_are_distinct_from_sticky_flags() {
    // FLOAT of 0x01000003 produces 0x4b800002 (RN) or 0x4b800001 (RZ).
    let rm = inputs(0xf02d, false);
    assert_eq!(rm, [Location::FpscrField(FpscrField::RoundingMode)]);
    // FCMP/EQ of the smallest positive subnormal and +0 writes T = DN.
    let dn = inputs(0xf024, false);
    assert_eq!(dn, [Location::FpscrField(FpscrField::DenormalMode)]);
    assert_eq!(
        Sh4Pr0Sz0::storage_relation(&rm[0], &dn[0]),
        StorageRelation::Disjoint
    );
    for double in [false, true] {
        assert_eq!(inputs(0xf025, double), dn);
        let add = inputs(0xf020, double);
        assert_eq!(add.len(), 2);
        assert!(add.contains(&rm[0]) && add.contains(&dn[0]));
        // Truncation has fixed rounding. Moving raw bits needs neither control.
        assert!(inputs(0xf03d, double).is_empty());
        assert!(inputs(0xf02c, double).is_empty());
    }
    // Every 32-bit integer is exactly representable in double precision.
    assert!(inputs(0xf02d, true).is_empty());
    // Widening a single is exact. Narrowing a double can round.
    assert_eq!(inputs(0xf0ad, true), dn);
    let ds = inputs(0xf0bd, true);
    assert_eq!(ds.len(), 2);
    assert!(ds.contains(&rm[0]) && ds.contains(&dn[0]));
}

#[test]
fn vector_inexact_is_unconditional_even_for_products_of_ones() {
    // §6.6, FIPR and FTRV. An exact 1+1 has no exception source.
    // Four products of 1.0, summed to 4.0, still set Cause.I and
    // Flag.I on these two instructions while preserving Flag.V.
    use AccessOccurrence::{Always, Conditional};
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        0,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    for (word, occurrence) in [(0xf0edu16, Always), (0xf1fd, Always), (0xf020, Conditional)] {
        let (_, facts) = Sh4Pr0Sz0::decode_with_semantics(&word.to_le_bytes(), &at).unwrap();
        let flags: Vec<_> = facts
            .location_accesses
            .iter()
            .filter(|a| a.location == Location::FpscrField(FpscrField::Flag))
            .map(|a| (a.kind, a.occurrence))
            .collect();
        assert_eq!(flags.len(), 2);
        for kind in [AccessKind::Read, AccessKind::Write] {
            assert!(
                flags.contains(&(kind, occurrence)),
                "{word:04x} {kind:?} {flags:?}"
            );
        }
    }
}
