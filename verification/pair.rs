//! A selector and an operand tuple are independent inputs. Never obtain
//! the encoder input from the decoder under test.
use typed_isa_core::TypedIsa;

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
    assert!(
        encoded.as_ref().is_ok_and(|e| e.as_slice() == bytes)
            && decoded
                .as_ref()
                .is_ok_and(|d| { d.instruction() == &expected && d.source().as_slice() == bytes }),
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
