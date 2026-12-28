//! Observe individual lanes and repeat restrictions through the public
//! static profile. The Lean side uses coordinates and a shared point.
use super::Rows;
use allegrex::{
    Allegrex, AnalysisPoint, Location, SemanticError,
    VectorComponent::*,
    VectorRegister,
    VectorSize::{self, *},
    VfpuPrefixState, decode_word,
};
use typed_isa_core::{StaticSemantics, StorageRelation::*};

fn vector(register: u32, size: VectorSize) -> Location {
    Location::VfpuVector {
        register: VectorRegister::new(register as u8).unwrap(),
        size,
    }
}

fn admitted(word: u32) -> u32 {
    let insn = decode_word(word, 0).unwrap();
    let at = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    match Allegrex::semantics(&insn, &at) {
        Ok(_) => 1,
        Err(
            SemanticError::VfpuRepeatOverlap { .. } | SemanticError::InvalidVhtfmDestination { .. },
        ) => 0,
        Err(error) => panic!("{word:08x}: {error}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for d in 0..128 {
        let cells = [X, Y, Z, W].map(|component| {
            let lane = Location::VfpuVectorLane {
                register: VectorRegister::new(d as u8).unwrap(),
                size: Quad,
                component,
            };
            let mut found =
                (0..128).filter(|&i| Allegrex::storage_relation(&lane, &vector(i, Single)) == Same);
            let scalar = found.next().unwrap();
            assert!(found.next().is_none());
            scalar
        });
        rows.check("quad-order", &[d], cells);
        let other = (d + 4) & 28;
        for s in 0..128 {
            let overlap = match Allegrex::storage_relation(&vector(d, Quad), &vector(s, Quad)) {
                Same | Overlapping => 1,
                Disjoint => 0,
                Unknown => panic!("quad views {d}, {s}"),
            };
            let qmul = |left, right| admitted(0xf280_8080 | d | left << 8 | right << 16);
            rows.check(
                "quad-repeat",
                &[d, s, other],
                [
                    overlap,
                    admitted(0xd012_8080 | d | s << 8),
                    qmul(s, other),
                    qmul(other, s),
                    qmul(s, s),
                    admitted(0xf180_8000 | d | other << 8 | s << 16),
                ],
            );
        }
    }
}
