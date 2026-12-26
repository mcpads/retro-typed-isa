// NEC VR4300 manual, JR and JALR, both Status.FR modes.
// A register-number constraint on execution does not lose the bytes.
use typed_isa_core::{
    ControlAction as A, ControlTarget as T, DelaySlotExecution, StaticSemantics, TypedIsa,
};
use vr4300::{AnalysisPoint as P, Vr4300Fr0, Vr4300Fr1};

const PC: u64 = 0x8000_0000;

fn at(p: u64) -> P {
    P::new(p)
}

#[test]
fn source_zero_has_a_direct_target_and_a_mandatory_slot() {
    for (word, expected) in [
        (
            0x0000_0008u32,
            A::Transfer {
                target: T::Direct(at(0)),
            },
        ),
        (
            0x0000_f809,
            A::LinkedTransfer {
                target: T::Direct(at(0)),
                return_site: at(PC + 8),
            },
        ),
    ] {
        let b = word.to_be_bytes();
        let (_, f) = Vr4300Fr0::decode_with_semantics(&b, &at(PC)).unwrap();
        assert_eq!(f.control_flow.action, expected);
        assert_eq!(f.control_flow.fallthrough, None);
        let slot = f.control_flow.delay_slot.unwrap();
        assert_eq!(slot.point, at(PC + 4));
        assert_eq!(slot.execution, DelaySlotExecution::Always);
    }
}

#[test]
fn identical_jalr_registers_are_encodable_but_not_defined() {
    for n in 0..32u32 {
        let w = 9 | (n << 21) | (n << 11);
        let b = w.to_be_bytes();
        let i = Vr4300Fr0::decode_one(&b, &PC).unwrap().into_instruction();
        assert_eq!(Vr4300Fr0::encode_one(&i, &PC).unwrap().as_slice(), b);
        assert!(
            matches!(
                Vr4300Fr0::semantics(&i, &at(PC)),
                Err(vr4300::SemanticError::AliasedLink { .. })
            ),
            "{w:08x}"
        );
        assert!(matches!(
            Vr4300Fr1::semantics(&i, &at(PC)),
            Err(vr4300::SemanticError::AliasedLink { .. })
        ));
    }
}
