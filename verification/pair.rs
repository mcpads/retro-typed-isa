//! A selector and an operand tuple are independent inputs. Never obtain
//! the encoder input from the decoder under test.
use typed_isa_core::{DecodedInstruction, InstructionBytes, TypedIsa};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Difference {
    Encoding,
    Decoding,
    Both,
}

// The negative controls exercise this exact decision on deliberately
// transposed codec outputs. Check the consumed source as well as its meaning.
pub(crate) fn compare<I: Eq>(
    bytes: &[u8],
    expected: &I,
    encoded: Option<&InstructionBytes>,
    decoded: Option<&DecodedInstruction<I>>,
) -> Result<(), Difference> {
    let enc = encoded.is_some_and(|e| e.as_slice() == bytes);
    let dec =
        decoded.is_some_and(|d| d.instruction() == expected && d.source().as_slice() == bytes);
    match (enc, dec) {
        (true, true) => Ok(()),
        (false, true) => Err(Difference::Encoding),
        (true, false) => Err(Difference::Decoding),
        (false, false) => Err(Difference::Both),
    }
}

#[track_caller]
pub(crate) fn check<P: TypedIsa>(pc: P::CodeLocation, bytes: &[u8], expected: P::Instruction) {
    let form = P::form(&expected);
    assert!(
        form.is_ok(),
        "{} rejected {bytes:02x?} as {expected:?} before placement, got {form:?}",
        P::PROFILE_ID
    );
    let encoded = P::encode_one(&expected, &pc);
    let decoded = P::decode_one(bytes, &pc);
    let result = compare(
        bytes,
        &expected,
        encoded.as_ref().ok(),
        decoded.as_ref().ok(),
    );
    assert!(
        result.is_ok(),
        "{} at {pc:?}, expected {expected:?} <-> {bytes:02x?}, got {encoded:02x?} and {decoded:?}",
        P::PROFILE_ID
    );
}

#[track_caller]
pub(crate) fn reject<P: TypedIsa>(pc: P::CodeLocation, bytes: &[u8]) {
    let decoded = P::decode_one(bytes, &pc);
    assert!(
        decoded.is_err(),
        "{} at {pc:?}, unexpected {bytes:02x?} -> {decoded:?}",
        P::PROFILE_ID
    );
}
