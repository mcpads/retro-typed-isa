//! 80386 PRM (1986), pp. 256–259, 291–292, 419–420. A dash in the
//! status summary means undefined. Only a blank promises preservation.
//! AAM imm8, including the already admitted zero-divisor fault, is
//! described in the IA-32 instruction reference under AAM.
use i386::{
    AddressSize, AnalysisPoint, Boundary, CodeLocation, Flag as F,
    GeneralRegister::{Byte, Word},
    I386Code16, InstructionSemantics, InterruptState,
    Location::{self as L, Flag, GeneralRegister as Reg},
    Register8::{Ah, Al},
    Register16::Ax,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always, Conditional},
    ControlAction, ControlBoundary, StaticSemantics,
};

fn facts(bytes: &[u8]) -> InstructionSemantics {
    let point = AnalysisPoint::new(
        CodeLocation::new(4, 0x100),
        InterruptState::Enabled,
        AddressSize::Bits16,
    );
    I386Code16::decode_with_semantics(bytes, &point).unwrap().1
}
fn access(f: &InstructionSemantics, kind: AccessKind, l: L) -> Option<AccessOccurrence> {
    let mut each = f
        .location_accesses
        .iter()
        .filter(|a| a.kind == kind && a.location == l);
    let occurrence = each.next().map(|a| a.occurrence);
    assert!(each.next().is_none());
    occurrence
}

#[test]
fn unpacked_adjust_tests_af_and_conditionally_updates_ah() {
    for opcode in [0x37, 0x3f] {
        let f = facts(&[opcode]);
        assert_eq!(access(&f, Read, Flag(F::Carry)), None);
        assert_eq!(access(&f, Read, Flag(F::AuxiliaryCarry)), Some(Always));
        for k in [Read, Write] {
            assert_eq!(access(&f, k, Reg(Word(Ax))), None);
            assert_eq!(access(&f, k, Reg(Byte(Al))), Some(Always));
            assert_eq!(access(&f, k, Reg(Byte(Ah))), Some(Conditional));
        }
    }
    for opcode in [0x27, 0x2f] {
        let f = facts(&[opcode]);
        for input in [F::AuxiliaryCarry, F::Carry] {
            assert_eq!(access(&f, Read, Flag(input)), Some(Always));
        }
    }
}

#[test]
fn aam_divides_al_while_aad_consumes_both_digits() {
    let f = facts(&[0xd4, 10]);
    assert_eq!(access(&f, Read, Reg(Byte(Al))), Some(Always));
    assert_eq!(access(&f, Read, Reg(Word(Ax))), None);
    assert_eq!(access(&f, Read, Reg(Byte(Ah))), None);
    assert_eq!(access(&f, Write, Reg(Word(Ax))), Some(Always));
    let f = facts(&[0xd5, 10]);
    for k in [Read, Write] {
        assert_eq!(access(&f, k, Reg(Word(Ax))), Some(Always));
    }
}

#[test]
fn zero_base_fault_cannot_publish_an_adjusted_ax() {
    let f = facts(&[0xd4, 0]);
    assert!(
        matches!(f.control_flow.action,ControlAction::Boundary(ControlBoundary::Trap {kind:Boundary::DivideError,resume:Some(p),..}) if p.location==CodeLocation::new(4, 0x100))
    );
    assert_eq!(f.control_flow.fallthrough, None);
    for r in [Word(Ax), Byte(Al), Byte(Ah)] {
        assert_eq!(access(&f, Write, Reg(r)), None);
    }
}

#[test]
fn modified_and_undefined_flags_cannot_preserve_a_previous_definition() {
    for bytes in [
        &[0x37][..],
        &[0x3f],
        &[0xd5, 10],
        &[0xd4, 10],
        &[0x27],
        &[0x2f],
    ] {
        let f = facts(bytes);
        for flag in [
            F::Carry,
            F::Parity,
            F::AuxiliaryCarry,
            F::Zero,
            F::Sign,
            F::Overflow,
        ] {
            assert_eq!(
                access(&f, Write, Flag(flag)),
                Some(Always),
                "{bytes:02x?} {flag:?}"
            );
        }
    }
}
