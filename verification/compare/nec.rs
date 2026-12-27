//! Both V-series profiles override decode_with_semantics. These branches
//! have canonical bytes, so standalone analysis must use the same extent.
use super::placement::decode;
use typed_isa_core::{StaticSemantics, TypedIsa};
use v30::{AnalysisPoint, Instruction, InstructionSemantics, V30};
use v30mz::V30Mz;

type Case = (&'static str, Instruction, InstructionSemantics);

pub(crate) fn branches(at: &AnalysisPoint, bytes: &[u8]) -> [Case; 4] {
    // decode also requires that the original bytes are reproduced exactly.
    let (op, base) = decode::<V30>(at, bytes);
    let (mz, checked) = decode::<V30Mz>(at, bytes);
    let one = V30::decode_one(bytes, &at.location).unwrap();
    let other = V30Mz::decode_one(bytes, &at.location).unwrap();
    assert_eq!(one.source().as_slice(), bytes);
    assert_eq!(other.source().as_slice(), bytes);
    assert_eq!(one.instruction(), &op, "V30 standalone decode");
    assert_eq!(other.instruction(), &mz, "V30MZ standalone decode");
    assert_eq!(v30mz::Instruction::new(op.clone()).unwrap(), mz);

    let direct = V30::semantics(one.instruction(), at).unwrap();
    let mz_direct = V30Mz::semantics(other.instruction(), at).unwrap();
    assert_eq!(direct.control_flow, base.control_flow, "V30 typed flow");
    assert_eq!(
        mz_direct.control_flow, checked.control_flow,
        "V30MZ typed flow"
    );
    [
        ("V30", op, base),
        ("V30MZ", mz.into_v_series(), checked),
        ("V30 typed", one.into_instruction(), direct),
        (
            "V30MZ typed",
            other.into_instruction().into_v_series(),
            mz_direct,
        ),
    ]
}
