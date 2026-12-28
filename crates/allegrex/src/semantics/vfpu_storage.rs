//! Physical VFPU aliases per Sony VFPU User's Manual §§8.1 and 8.3.
//! A bit denotes one 32-bit cell of the eight 4x4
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
        Quad if matrix && id >= 64 => return None,
        // Quad vectors can begin at cell two and wrap in the same line.
        Quad => (id >> 6) * 2,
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
            let pos = pos % 4;
            let (row, col) = if transposed { (line, pos) } else { (pos, line) };
            bits |= 1u128 << (block * 16 + row * 4 + col);
        }
    }
    Some(bits)
}

// Sony VFPU User's Manual §§5.5.1–2 and the repeat instructions in
// the latency table. Check the named views, irrespective of prefixes.
// Equal physical sets alone cannot establish the same access direction.
pub(super) fn validate_repeat(
    instruction: &super::VfpuInstruction,
) -> Result<(), super::SemanticError> {
    use super::{SemanticError, VfpuOperands as O, VfpuOperation::*, vfpu_matrix, vfpu_vector};

    let form = instruction.form();
    let operation = form.operation();
    let Some(size @ (VectorSize::Pair | VectorSize::Triple | VectorSize::Quad)) = form.size()
    else {
        return Ok(());
    };
    let mask =
        |view| cells(&view).ok_or(SemanticError::UnresolvedVfpuRepeatView { operation, view });
    let check = |destination: Location, input: Location| {
        // These eleven forms prohibit even an identical source/destination.
        let strict = matches!(
            operation,
            MatrixMultiply
                | Transform2
                | Transform3
                | Transform4
                | HomogeneousTransform2
                | HomogeneousTransform3
                | HomogeneousTransform4
                | CrossProductQuaternion
                | QuaternionMultiply
        );
        if mask(destination)? & mask(input)? != 0 && (strict || input != destination) {
            return Err(SemanticError::VfpuRepeatOverlap {
                operation,
                destination,
                input,
            });
        }
        Ok(())
    };
    let vector = |r| vfpu_vector(r, size);
    let matrix = |r| vfpu_matrix(r, size);
    let scalar = |r| vfpu_vector(r, VectorSize::Single);
    match *instruction.operands() {
        O::MatrixVectorTransform {
            destination,
            matrix: source,
            vector: target,
        } => {
            // Sony VFPU Instruction Manual pp. 153, 155, 157. The
            // destination restriction is independent of overlap.
            if matches!(
                operation,
                HomogeneousTransform2 | HomogeneousTransform3 | HomogeneousTransform4
            ) && destination.index() >= 64
            {
                return Err(SemanticError::InvalidVhtfmDestination {
                    operation,
                    destination,
                });
            }
            check(vector(destination), matrix(source))?;
            // The last homogeneous coordinate contributes no data, but
            // the register constraint covers the entire named vector.
            check(vector(destination), vector(target))
        }
        O::ThreeMatrices {
            destination,
            left,
            right,
        } => {
            check(matrix(destination), matrix(left))?;
            check(matrix(destination), matrix(right))
        }
        O::ThreeVectors {
            destination,
            left,
            right,
        } if matches!(operation, CrossProductQuaternion | QuaternionMultiply) => {
            check(vector(destination), vector(left))?;
            check(vector(destination), vector(right))
        }
        O::MatrixScale {
            destination,
            source,
            scale,
        } => {
            check(matrix(destination), matrix(source))?;
            check(matrix(destination), scalar(scale))
        }
        O::TwoMatrices {
            destination,
            source,
        } => check(matrix(destination), matrix(source)),
        O::ImmediateAndTwoVectors {
            destination,
            source,
            ..
        } if operation == Rotate => check(vector(destination), scalar(source)),
        O::TwoVectors {
            destination,
            source,
        } if matches!(
            operation,
            ArcSine
                | Cosine
                | Exponential2
                | Logarithm2
                | NegativeReciprocal
                | NegativeSine
                | Reciprocal
                | ReciprocalExponential2
                | ReciprocalSquareRoot
                | Sine
                | SquareRoot
        ) =>
        {
            check(vector(destination), vector(source))
        }
        _ => Ok(()),
    }
}
