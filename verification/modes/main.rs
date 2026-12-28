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
mod vfpu_storage;
mod vr;

#[path = "../nec_address.rs"]
mod nec_address;
#[path = "../tlcs_addresses.rs"]
mod tlcs_addresses;

#[path = "../powerpc.rs"]
mod powerpc;

#[test]
fn powerpc_quantized_offsets() {
    powerpc::quantized_offsets(false);
}

#[test]
fn powerpc_floating_modes() {
    powerpc::floating(false);
}

#[test]
fn powerpc_primary_modes() {
    powerpc::primary(false);
}

#[test]
fn powerpc_extended_modes() {
    powerpc::extended(false);
}

#[path = "../mips.rs"]
mod mips;
#[test]
fn psx_modes() {
    mips::psx(false);
}

#[test]
fn vr4300_except_cop1_modes() {
    mips::vr4300(false);
}

mod vu;

#[test]
fn ee_except_cop1_cop2_modes() {
    mips::ee(false);
}

#[test]
fn allegrex_vfpu_modes() {
    mips::vfpu(false);
}

#[test]
fn allegrex_except_cop1_vfpu_modes() {
    mips::allegrex(false);
}
