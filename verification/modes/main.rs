//! Cartesian products of operand fields for the selected encoding modes.
//! Keep the expected instruction independent of both production directions.
#[path = "../pair.rs"]
mod pair;
use pair::check;
use typed_isa_core::TypedIsa;

#[track_caller]
fn reject<P: TypedIsa>(pc: P::CodeLocation, bytes: &[u8]) {
    let decoded = P::decode_one(bytes, &pc);
    assert!(
        decoded.is_err(),
        "{} at {pc:?}, unexpected {bytes:02x?} -> {decoded:?}",
        P::PROFILE_ID
    );
}

#[track_caller]
fn unencodable<P: TypedIsa>(pc: P::CodeLocation, instruction: P::Instruction) {
    let encoded = P::encode_one(&instruction, &pc);
    assert!(
        encoded.is_err(),
        "{} at {pc:?}, unexpected {instruction:?} -> {encoded:02x?}",
        P::PROFILE_ID
    );
}

mod arm;
mod arm32;
mod byte;
mod cop1;
mod intel;
mod m68k;
mod mos;
mod nec;
mod tlcs;
mod vr;

#[path = "../nec_address.rs"]
mod nec_address;
#[path = "../tlcs_addresses.rs"]
mod tlcs_addresses;
