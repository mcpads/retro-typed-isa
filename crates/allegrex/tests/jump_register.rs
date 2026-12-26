// MIPS32 Vol II, JR/JALR and REGIMM link restrictions.
// A register-number constraint on execution does not lose the bytes.
use allegrex::{Allegrex, AnalysisPoint as P, VfpuPrefixState as Prefix};
use typed_isa_core::{
    ControlAction as A, ControlTarget as T, DelaySlotExecution, StaticSemantics, TypedIsa,
};

const PC: u32 = 0x8000_0000;

fn at(p: u32) -> P {
    P::new(p, Prefix::inactive())
}
fn after(p: u32) -> P {
    P::new(p, Prefix::unknown())
}

#[test]
fn source_zero_has_a_direct_target_and_a_mandatory_slot() {
    for (word, expected) in [
        (
            0x0000_0008u32,
            A::Transfer {
                target: T::Direct(after(0)),
            },
        ),
        (
            0x0000_f809,
            A::LinkedTransfer {
                target: T::Direct(after(0)),
                return_site: after(PC + 8),
            },
        ),
    ] {
        let b = word.to_le_bytes();
        let (_, f) = Allegrex::decode_with_semantics(&b, &at(PC)).unwrap();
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
        let b = w.to_le_bytes();
        let i = Allegrex::decode_one(&b, &PC).unwrap().into_instruction();
        assert_eq!(Allegrex::encode_one(&i, &PC).unwrap().as_slice(), b);
        assert!(
            matches!(
                Allegrex::semantics(&i, &at(PC)),
                Err(allegrex::SemanticError::AliasedLink { .. })
            ),
            "{w:08x}"
        );
    }
}

#[test]
fn register_31_is_excluded_only_from_linking_sign_branches() {
    for rt in [0, 1, 2, 3, 16, 17, 18, 19] {
        let w = 0x07e0_0001u32 | (rt << 16);
        let i = Allegrex::decode_one(&w.to_le_bytes(), &PC)
            .unwrap()
            .into_instruction();
        assert_eq!(Allegrex::semantics(&i, &at(PC)).is_ok(), rt < 16, "{w:08x}");
    }
}

#[test]
fn local_control_checks_operand_restrictions_without_assuming_vfpu_prefixes() {
    for w in [0x0020_0809u32, 0x07f1_0001] {
        let mut asm = allegrex::Assembler::new();
        asm.emit(allegrex::decode_word(w, PC).unwrap());
        asm.emit(allegrex::decode_word(0, PC + 4).unwrap());
        assert!(matches!(
            asm.assemble(PC),
            Err(allegrex::AssemblerError::Semantics(
                allegrex::SemanticError::AliasedLink { .. }
            ))
        ));
    }
}
