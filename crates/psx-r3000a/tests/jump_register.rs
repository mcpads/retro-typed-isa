// IDT R30xx Appendix A, JR and JALR.
// A register-number constraint on execution does not lose the bytes.
use psx_r3000a::PsxR3000A;
use typed_isa_core::{
    ControlAction as A, ControlTarget as T, DelaySlotExecution, StaticSemantics, TypedIsa,
};

const PC: u32 = 0x8000_0000;

#[test]
fn source_zero_has_a_direct_target_and_a_mandatory_slot() {
    for (word, expected) in [
        (
            0x0000_0008u32,
            A::Transfer {
                target: T::Direct(0),
            },
        ),
        (
            0x0000_f809,
            A::LinkedTransfer {
                target: T::Direct(0),
                return_site: PC + 8,
            },
        ),
    ] {
        let b = word.to_le_bytes();
        let (_, f) = PsxR3000A::decode_with_semantics(&b, &PC).unwrap();
        assert_eq!(f.control_flow.action, expected);
        assert_eq!(f.control_flow.fallthrough, None);
        let slot = f.control_flow.delay_slot.unwrap();
        assert_eq!(slot.point, PC + 4);
        assert_eq!(slot.execution, DelaySlotExecution::Always);
    }
}

#[test]
fn identical_jalr_registers_are_encodable_but_not_defined() {
    for n in 0..32u32 {
        let w = 9 | (n << 21) | (n << 11);
        let b = w.to_le_bytes();
        let i = PsxR3000A::decode_one(&b, &PC).unwrap().into_instruction();
        assert_eq!(PsxR3000A::encode_one(&i, &PC).unwrap().as_slice(), b);
        assert!(
            matches!(
                PsxR3000A::semantics(&i, &PC),
                Err(psx_r3000a::SemanticError::AliasedLink { .. })
            ),
            "{w:08x}"
        );
        assert_eq!(i.written_gpr(), None);
    }
}
