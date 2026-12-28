//! Sony VFPU User's Manual §§5.5, 8.1–8.3. Each product starts
//! with the two or three fields of the instruction diagram. Look up
//! cells by their *scalar* numbers. Keep register spelling separate
//! from set equality for identical-source exceptions.
use super::vfpu_storage::{labels, matrix, vector};
use allegrex::{
    Allegrex, AnalysisPoint, Location, SemanticError as E, VectorSize::*, VfpuPrefixState,
    decode_word,
};
use typed_isa_core::StaticSemantics;

const PC: u32 = 0x0880_0000;
const AT: AnalysisPoint = AnalysisPoint::new(PC, VfpuPrefixState::inactive());
const SHAPES: [(allegrex::VectorSize, u32); 3] = [(Pair, 0x80), (Triple, 0x8000), (Quad, 0x8080)];

type Masks = [Option<u128>; 128];
fn views(group: impl Fn(u8) -> Location) -> Masks {
    let all = labels();
    std::array::from_fn(|id| {
        all.get(&group(id as u8))
            .map(|cells| cells.iter().fold(0, |m, n| m | 1u128 << n))
    })
}

#[derive(Debug, Clone, Copy)]
enum Rule {
    Disjoint,
    IdenticalSourceAllowed,
    Homogeneous,
}

fn product(opcode: u32, d: &Masks, s: &Masks, t: Option<&Masks>, rule: Rule) {
    let mut count = 0;
    for (dest, &written) in d.iter().enumerate() {
        for (left, &source) in s.iter().enumerate() {
            // VMMUL's encoded VS is a transpose. It occupies exactly
            // the same cells as the named left operand for every legal
            // submatrix and has no identical-operand exception.
            let identical = matches!(rule, Rule::IdenticalSourceAllowed) && dest == left;
            let right: &[Option<u128>] = match t {
                Some(values) => values,
                None => &[Some(0)],
            };
            for (index, &target) in right.iter().enumerate() {
                let word = opcode | dest as u32 | (left as u32) << 8 | (index as u32) << 16;
                let instruction = decode_word(word, PC).unwrap();
                let result = Allegrex::semantics(&instruction, &AT);
                let resolved = written.is_some() && source.is_some() && target.is_some();
                let input = if identical { 0 } else { source.unwrap_or(0) } | target.unwrap_or(0);
                let conflict = written.unwrap_or(0) & input != 0;
                // Sony VFPU Instruction Manual pp. 153, 155, 157.
                let restricted = matches!(rule, Rule::Homogeneous) && dest >= 64;
                // There may be more than one independently valid error.
                let valid = match &result {
                    Ok(_) => resolved && !restricted && !conflict,
                    Err(E::InvalidVhtfmDestination { destination, .. }) => {
                        restricted && usize::from(destination.index()) == dest
                    }
                    Err(E::VfpuRepeatOverlap { .. }) => conflict,
                    Err(E::UnresolvedVfpuRepeatView { .. }) => !resolved,
                    Err(_) => false,
                };
                assert!(valid, "{word:08x} {rule:?} {instruction:?} {result:?}");
                count += 1;
            }
        }
    }
    assert_eq!(
        count,
        if t.is_some() {
            128 * 128 * 128
        } else {
            128 * 128
        }
    );
}

#[test]
fn matrix_products_and_scales() {
    let scalar = views(|i| vector(i, Single));
    for (size, bits) in SHAPES {
        let m = views(|i| matrix(i, size));
        product(0xf000_0000 | bits, &m, &m, Some(&m), Rule::Disjoint);
        product(
            0xf200_0000 | bits,
            &m,
            &m,
            Some(&scalar),
            Rule::IdenticalSourceAllowed,
        );
        product(
            0xf380_0000 | bits,
            &m,
            &m,
            None,
            Rule::IdenticalSourceAllowed,
        );
    }
}

#[test]
fn transforms_including_the_last_homogeneous_lane() {
    for (size, full, homogeneous) in [
        (Pair, 0xf080_0080, 0xf080_0000),
        (Triple, 0xf100_8000, 0xf100_0080),
        (Quad, 0xf180_8080, 0xf180_8000),
    ] {
        let v = views(|i| vector(i, size));
        let m = views(|i| matrix(i, size));
        product(full, &v, &m, Some(&v), Rule::Disjoint);
        product(homogeneous, &v, &m, Some(&v), Rule::Homogeneous);
    }
}

#[test]
fn vector_products_and_rotations() {
    for (size, opcode) in [(Triple, 0xf280_8000), (Quad, 0xf280_8080)] {
        let v = views(|i| vector(i, size));
        product(opcode, &v, &v, Some(&v), Rule::Disjoint);
    }
    let scalar = views(|i| vector(i, Single));
    for (size, bits) in SHAPES {
        let v = views(|i| vector(i, size));
        for rotation in 0..32 {
            product(
                0xf3a0_0000 | rotation << 16 | bits,
                &v,
                &scalar,
                None,
                Rule::Disjoint,
            );
        }
    }
}

#[test]
fn repeat_unary_vectors() {
    // All pair, triple and quad scalarized functions in §8.2.
    for (size, bits) in SHAPES {
        let v = views(|i| vector(i, size));
        for high in [
            0xd010, 0xd011, 0xd012, 0xd013, 0xd014, 0xd015, 0xd016, 0xd017, 0xd018, 0xd01a, 0xd01c,
        ] {
            product(
                high << 16 | bits,
                &v,
                &v,
                None,
                Rule::IdenticalSourceAllowed,
            );
        }
    }
}
