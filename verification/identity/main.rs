//! Compare independently specified byte strings and instruction values.
#[path = "../pair.rs"]
mod pair;
use typed_isa_core::TypedIsa;

#[track_caller]
fn check<P: TypedIsa>(pc: P::CodeLocation, bytes: &[u8], expected: P::Instruction) {
    let form = P::form(&expected);
    assert!(
        form.is_ok(),
        "{} rejected {bytes:02x?} as {expected:?} before placement, got {form:?}",
        P::PROFILE_ID
    );
    pair::check::<P>(pc, bytes, expected);
}

mod arm;
mod game_boy;
mod intel;
mod m68k;
mod mips_fields;
mod mips_float;
mod mos;
mod nec;
mod powerpc;
mod ps2;
mod ps2_mmi;
mod psx;
mod superh;
mod tlcs;
mod v810;
mod vfpu;
mod zilog;
