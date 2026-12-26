//! Physical VFPU aliases. See the PSPDEV VFPU register file diagrams
//! and YAPSPD §4.5.1. A bit denotes one 32-bit cell of the eight 4x4
//! matrices, numbered by matrix, row and column. No lane wraps into
//! another matrix. Noncanonical views have no assumed hardware mapping.

use super::{Location, VectorSize, active_components};
use typed_isa_core::StorageRelation;

pub(super) fn relation(left: &Location, right: &Location) -> StorageRelation {
    use StorageRelation::*;
    match (cells(left), cells(right)) {
        (Some(a), Some(b)) if a == b => Same,
        (Some(a), Some(b)) if a & b == 0 => Disjoint,
        (Some(_), Some(_)) => Overlapping,
        _ => Unknown,
    }
}

fn cells(location: &Location) -> Option<u128> {
    use Location::*;
    use VectorSize::*;

    let (id, size, lane, matrix) = match *location {
        VfpuVector { register, size } => (register.index(), size, None, false),
        VfpuVectorLane {
            register,
            size,
            component,
        } => (register.index(), size, Some(component as u8), false),
        VfpuMatrix { register, size } => (register.index(), size, None, true),
        _ => return None,
    };
    let len = active_components(size).len() as u8;
    if lane.is_some_and(|n| n >= len) {
        return None;
    }
    let block = (id >> 2) & 7;
    let fixed = id & 3;
    // A scalar uses both upper bits for its row. In a larger view
    // bit 5 selects rows instead of columns and bit 6 selects a start.
    let transposed = size != Single && id & 32 != 0;
    let start = match size {
        Single => id >> 5,
        Pair => (id >> 6) * 2,
        Triple => id >> 6,
        Quad if id < 64 => 0,
        Quad => return None,
    };
    let lines = if matrix {
        match (size, fixed) {
            (Pair, 0 | 2) | (Triple, 0 | 1) | (Quad, 0) => len,
            _ => return None,
        }
    } else {
        1
    };
    let first = start + lane.unwrap_or(0);
    let count = if lane.is_some() { 1 } else { len };
    let mut bits = 0;
    for line in fixed..fixed + lines {
        for pos in first..first + count {
            let (row, col) = if transposed { (line, pos) } else { (pos, line) };
            bits |= 1u128 << (block * 16 + row * 4 + col);
        }
    }
    Some(bits)
}
