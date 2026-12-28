//! PSPDEV prefix restrictions and VCMP predicates. Selectors in constant
//! positions and positions beyond the suffix do not address the input.
use super::*;
use crate::{VfpuCompareCondition, VfpuForm, codec::decode_source_prefix};

fn legal(word: u32, n: u32) -> bool {
    (0..n).all(|lane| word & (0x1000 << lane) != 0 || (word >> (2 * lane)) & 3 < n)
}

#[kani::proof]
#[kani::unwind(6)]
fn vcmp_both_prefixes() {
    let n = u32::from(kani::any::<u8>() & 3) + 1;
    let size = match n {
        1 => VectorSize::Single,
        2 => VectorSize::Pair,
        3 => VectorSize::Triple,
        _ => VectorSize::Quad,
    };
    let cc = kani::any::<u8>() & 15;
    let s = kani::any::<u32>() & 0xfffff;
    let t = kani::any::<u32>() & 0xfffff;
    let op = VfpuInstruction::new(
        VfpuForm::new(VfpuOperation::Compare, Some(size)).unwrap(),
        VfpuOperands::Compare {
            condition: VfpuCompareCondition::from_field(cc),
            left: VectorRegister::new(4).unwrap(),
            right: VectorRegister::new(8).unwrap(),
        },
    )
    .unwrap();
    let state = VfpuPrefixState {
        source: SourcePrefixState::Known(decode_source_prefix(s)),
        target: SourcePrefixState::Known(decode_source_prefix(t)),
        destination: DestinationPrefixState::Inactive,
    };
    let need_s = cc != 0 && cc != 4;
    let need_t = need_s && cc < 8;
    let expected = if need_s && !legal(s, n) {
        Some(VfpuControlRegister::SourcePrefix)
    } else if need_t && !legal(t, n) {
        Some(VfpuControlRegister::TargetPrefix)
    } else {
        None
    };
    let actual = match validate_prefixes(&op, state) {
        Ok(()) => None,
        Err(SemanticError::ProhibitedPrefix { control, .. }) => Some(control),
        Err(_) => panic!("unexpected prefix error"),
    };
    assert_eq!(actual, expected);
}

// Sony VFPU User's Manual §§8.1 and 8.3.2. Index 64 starts at the
// third cell. Columns step by 32 in S notation, rows by one.
#[kani::proof]
#[kani::unwind(6)]
fn quad_line_and_lane() {
    use VectorComponent::*;
    use VectorSize::*;
    let bank = kani::any::<u8>() & 7;
    let fixed = kani::any::<u8>() & 3;
    let row = kani::any::<bool>();
    let rotated = kani::any::<bool>();
    let lane = kani::any::<u8>() & 3;
    let component = [X, Y, Z, W][usize::from(lane)];
    let offset = if rotated {
        [2, 3, 0, 1][usize::from(lane)]
    } else {
        lane
    };
    let index = 4 * bank + fixed + 32 * u8::from(row);
    let ordinary = VectorRegister::new(index).unwrap();
    let view = VectorRegister::new(index + 64 * u8::from(rotated)).unwrap();
    let (x, y) = if row {
        (offset, fixed)
    } else {
        (fixed, offset)
    };
    let scalar = VectorRegister::new(4 * bank + x + 32 * y).unwrap();
    assert_eq!(
        vfpu_storage::relation(
            &vfpu_vector_lane(view, Quad, component),
            &vfpu_vector(scalar, Single)
        ),
        StorageRelation::Same,
    );
    assert_eq!(
        vfpu_storage::relation(&vfpu_vector(view, Quad), &vfpu_vector(ordinary, Quad)),
        StorageRelation::Same,
    );
}

fn quad_disjoint(a: u8, b: u8) -> bool {
    // In the same block all rows intersect all columns. Two parallel
    // lines coincide exactly when they have the same fixed coordinate.
    (a / 4 % 8 != b / 4 % 8) || (a / 32 % 2 == b / 32 % 2 && a % 4 != b % 4)
}

#[kani::proof]
#[kani::unwind(6)]
fn repeat_quad_operand_constraints() {
    use VfpuOperation::*;
    let d = kani::any::<u8>() & 127;
    let s = kani::any::<u8>() & 127;
    let destination = VectorRegister::new(d).unwrap();
    let source = VectorRegister::new(s).unwrap();
    let make = |operation, operands| {
        VfpuInstruction::new(
            VfpuForm::new(operation, Some(VectorSize::Quad)).unwrap(),
            operands,
        )
        .unwrap()
    };
    let sine = make(
        Sine,
        VfpuOperands::TwoVectors {
            destination,
            source,
        },
    );
    assert_eq!(
        vfpu_storage::validate_repeat(&sine).is_ok(),
        d == s || quad_disjoint(d, s)
    );

    // The matrix occupies its entire 4x4 bank. VHTFM4.Q prohibits
    // an upper destination even if all inputs are disjoint.
    let bank = kani::any::<u8>() & 7;
    let matrix = MatrixRegister::new(4 * bank + 32 * u8::from(kani::any::<bool>())).unwrap();
    let transform = make(
        HomogeneousTransform4,
        VfpuOperands::MatrixVectorTransform {
            destination,
            matrix,
            vector: source,
        },
    );
    let allowed = d < 64 && d / 4 % 8 != bank && quad_disjoint(d, s);
    assert_eq!(vfpu_storage::validate_repeat(&transform).is_ok(), allowed);
}

// ALLEGREX Instruction Manual p. 45. Any possible slot assignment to
// either the captured target or the link is prohibited. Writes to the
// zero register have no architectural destination.
#[kani::proof]
#[kani::unwind(3)]
fn jalr_slot_registers() {
    let register = || GeneralRegister::new(kani::any::<u8>() & 31).unwrap();
    let source = register();
    let link = register();
    kani::assume(source != link);
    let operand = register();
    let owner = Instruction::JumpRegister {
        source,
        link: Some(link),
    };
    let write: bool = kani::any();
    let mut facts = Vec::with_capacity(1);
    if write {
        let when = if kani::any() {
            AccessOccurrence::Always
        } else {
            AccessOccurrence::Conditional
        };
        write_gpr(&mut facts, operand, when);
    } else {
        read_gpr(&mut facts, operand);
    }
    let expected = if write && operand.index() != 0 && (operand == source || operand == link) {
        Err(SemanticError::DelaySlotWrite { register: operand })
    } else {
        Ok(())
    };
    assert_eq!(slot::validate(&owner, &Instruction::Nop, &facts), expected);
}
