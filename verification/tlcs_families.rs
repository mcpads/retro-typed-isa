//! CPU900H-42..46, -158..167 and Appendix C. An address prefix,
//! a selector and subsequent data bytes are separate inputs.
use super::pair::{check, reject};
use tlcs900h::{
    GeneralRegister, Instruction as I,
    OperandSize::{self, *},
    Tlcs900H,
};
use typed_isa_core::TypedIsa;

#[path = "predicates/tlcs_ops.rs"]
mod fields;
#[path = "predicates/tlcs.rs"]
pub(crate) mod ldc;
use fields::{ALU, BITS, CC, SHIFT, reg};

#[path = "tlcs_families/memory.rs"]
mod memory;
pub(crate) use memory::addresses;

fn general(code: u8, width: u8) -> Option<GeneralRegister> {
    (matches!(code,0x00..=0x3f|0xd0..=0xff) && code % width == 0)
        .then(|| GeneralRegister::new(code).unwrap())
}

fn count(z: u8) -> u8 {
    match z {
        0 => 8,
        n => n,
    }
}

// Always provide sufficient trailing bytes for a rejection. Otherwise
// mistaking a reserved selector for a longer form can still pass.
#[track_caller]
fn verify(raw: &[u8], expected: Option<(I, usize, bool)>) -> bool {
    if let Some((i, len, allowed)) = expected {
        if allowed {
            check::<Tlcs900H>(0, &raw[..len], i);
            return true;
        }
        assert!(
            Tlcs900H::form(&i).is_err() && Tlcs900H::encode_one(&i, &0).is_err(),
            "unexpected {i:?} at {raw:02x?}"
        );
    }
    reject::<Tlcs900H>(0, raw);
    false
}

#[path = "tlcs_families/register.rs"]
mod register;
pub(crate) use register::registers;

#[path = "tlcs_families/primary.rs"]
mod primary;
pub(crate) use primary::primary_fields;
