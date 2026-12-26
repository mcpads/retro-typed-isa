//! PSP VFPU documentation, SVL.Q and SVR.Q select 1 to 4 components.
use allegrex::{Allegrex, AnalysisPoint, Location, VectorComponent as V, VfpuPrefixState};
use typed_isa_core::{AccessKind, AccessOccurrence as O, StaticSemantics};

fn components(word: u32) -> [Option<O>; 4] {
    let (_, f) = Allegrex::decode_with_semantics(
        &word.to_le_bytes(),
        &AnalysisPoint::new(0, VfpuPrefixState::inactive()),
    )
    .unwrap();
    let mut result = [None; 4];
    for x in f.location_accesses {
        if x.kind != AccessKind::Read {
            continue;
        }
        match x.location {
            Location::VfpuVectorLane { component, .. } => {
                result[component as usize] = Some(x.occurrence)
            }
            Location::VfpuVector { .. } => result.fill(Some(x.occurrence)),
            _ => {}
        }
    }
    result
}
#[test]
fn fixed_addresses_select_complete_words_in_register_order() {
    let a = Some(O::Always);
    assert_eq!(components(0xf401_0000), [None, None, None, a]);
    assert_eq!(components(0xf401_0004), [None, None, a, a]);
    assert_eq!(components(0xf401_000e), [a, None, None, None]);
    assert_eq!(components(0xf401_0006), [a, a, a, None]);
}
#[test]
fn only_one_component_is_unconditional_for_unknown_alignment() {
    for (word, always) in [(0xf481_0000, V::W), (0xf481_0002, V::X)] {
        let mut expected = [Some(O::Conditional); 4];
        expected[always as usize] = Some(O::Always);
        assert_eq!(components(word), expected);
    }
}
