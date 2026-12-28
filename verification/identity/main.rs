//! A selector and an operand tuple are independent inputs. Never obtain
//! the encoder input from the decoder under test.
use typed_isa_core::TypedIsa;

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

#[track_caller]
fn check<P: TypedIsa>(pc: P::CodeLocation, bytes: &[u8], expected: P::Instruction) {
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
