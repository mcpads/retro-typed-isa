// PSPDEV VFPU documentation, VCMP, VCMOVT/F and VHTFM.
// https://pspdev.github.io/vfpu-docs/
use allegrex::{
    Allegrex, AnalysisPoint, InstructionSemantics, Location as L, VectorSize,
    VfpuControlRegister as C, VfpuPrefixState, decode_word, encode_word,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics,
};

const POINT: AnalysisPoint = AnalysisPoint::new(0x0880_0000, VfpuPrefixState::inactive());
fn facts(w: u32) -> InstructionSemantics {
    Allegrex::semantics(&decode_word(w, POINT.location).unwrap(), &POINT).unwrap()
}
fn cc(f: &InstructionSemantics, kind: AccessKind) -> u8 {
    let mut bits = 0;
    for a in &f.location_accesses {
        match a.location {
            L::VfpuCondition(k) => {
                assert_eq!((a.kind, a.occurrence), (kind, Always));
                bits |= 1 << k.index();
            }
            L::VfpuControl(C::Condition) => panic!("unexpected access to the entire CC register"),
            _ => (),
        }
    }
    bits
}

#[test]
fn compare_updates_only_active_lanes_and_both_summary_bits() {
    for (word, expected) in [
        (0x6c04_0001, 0x31),
        (0x6c04_0081, 0x33),
        (0x6c04_8001, 0x37),
        (0x6c04_8081, 0x3f),
    ] {
        assert_eq!(cc(&facts(word), Write), expected);
    }
}

#[test]
fn comparison_predicate_selects_its_input_operands() {
    for pred in 0..16 {
        let f = facts(0x6c04_0080 | pred);
        let mut seen = [0, 0];
        for a in f.location_accesses {
            if let L::VfpuVectorLane { register, .. } = a.location {
                assert_eq!((a.kind, a.occurrence), (Read, Always));
                seen[usize::from(register.index() / 4)] += 1;
            }
        }
        let expected = match pred {
            0 | 4 => [0, 0],
            8..=15 => [2, 0],
            _ => [2, 2],
        };
        assert_eq!(seen, expected, "predicate {pred}");
    }
}

#[test]
fn move_uses_a_common_bit_or_one_bit_per_component() {
    for base in [0xd2a0_8008, 0xd2a8_8008] {
        for (k, mask) in [(0, 1), (4, 0x10), (5, 0x20), (6, 7)] {
            let f = facts(base | (k << 16));
            assert_eq!(cc(&f, Read), mask);
            let mut seen = [0, 0];
            for a in f.location_accesses {
                if matches!(a.location, L::VfpuVectorLane { .. }) {
                    assert_eq!(a.occurrence, Conditional);
                    seen[usize::from(a.kind == Write)] += 1;
                }
            }
            assert_eq!(seen, [3, 3]);
        }
    }
}

#[test]
fn unspecified_move_selector_round_trips_without_normal_facts() {
    for w in [0xd2a7_8088, 0xd2af_8088] {
        let i = decode_word(w, POINT.location).unwrap();
        assert_eq!(encode_word(&i, POINT.location), Ok(w));
        assert_eq!(
            Allegrex::semantics(&i, &POINT),
            Err(allegrex::SemanticError::UnspecifiedMoveCondition)
        );
        assert!(matches!(
            allegrex::Assembler::new().emit(i).assemble(POINT.location),
            Err(allegrex::AssemblerError::Semantics(
                allegrex::SemanticError::UnspecifiedMoveCondition
            ))
        ));
    }
}

#[test]
fn homogeneous_transform_supplies_the_final_coordinate() {
    for (w, sz, expected) in [
        (0xf084_0008, VectorSize::Pair, 1),
        (0xf104_0088, VectorSize::Triple, 3),
        (0xf184_8008, VectorSize::Quad, 7),
    ] {
        let mut mask = 0u8;
        for a in facts(w).location_accesses {
            if let (
                Read,
                L::VfpuVectorLane {
                    size,
                    component,
                    register,
                },
            ) = (a.kind, a.location)
            {
                assert_eq!(register.index(), 4);
                assert_eq!(size, sz);
                mask |= 1 << component as u8;
            }
        }
        assert_eq!(mask, expected);
    }
}

// VFPU User's Manual §2.6, pp. 19–21, VFPU_CC has six bits.
// VFPU Instruction Manual, pp. 11–14, BVF/T(L) index the register
// directly. The per-lane VCMOV rule does not apply.
#[test]
fn condition_branch_requires_a_physical_bit() {
    for kind in 0..4 {
        for bit in 0..8 {
            let word = 0x4900_0004 | bit << 18 | kind << 16;
            let op = decode_word(word, POINT.location).unwrap();
            assert_eq!(encode_word(&op, POINT.location), Ok(word));
            let facts = Allegrex::semantics(&op, &POINT);
            let assembled = allegrex::Assembler::new().emit(op).assemble(POINT.location);
            assert_eq!(
                (facts.is_ok(), assembled.is_ok()),
                (bit < 6, bit < 6),
                "{word:08x}"
            );
            if let Ok(facts) = facts {
                assert_eq!(cc(&facts, Read), 1 << bit);
            }
        }
    }
}

#[test]
fn no_physical_overlap_claim_for_a_move_selector() {
    use typed_isa_core::StorageRelation::{Overlapping, Unknown};
    let whole = L::VfpuControl(C::Condition);
    for i in 0..8 {
        let bit = L::VfpuCondition(allegrex::VfpuConditionBit::new(i).unwrap());
        let expected = if i < 6 { Overlapping } else { Unknown };
        assert_eq!(Allegrex::storage_relation(&whole, &bit), expected, "{i}");
        assert_eq!(Allegrex::storage_relation(&bit, &whole), expected, "{i}");
    }
}
