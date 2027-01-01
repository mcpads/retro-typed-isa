//! Independent RP2A03 selector coverage derived from architecture sources.
//!
//! Documented selectors come from MOS Technology's *MCS6500 Microcomputer
//! Family Programming Manual* (1976), Appendix D, "Operation Code Instruction
//! Listing Hexadecimal Sequence". The remaining physical NMOS selectors and
//! their addressing modes come from NESdev's hardware-research matrix,
//! revision 23975:
//! https://www.nesdev.org/w/index.php?title=CPU_unofficial_opcodes&oldid=23975
//!
//! NESdev calls the halt family `STP`; this profile uses the established `KIL`
//! spelling so it cannot be confused with a documented later-CPU instruction.
//! The fixture is not generated from `OPCODE_TABLE`, `InstructionForm::all()`,
//! `opcode_is_documented`, or the production decoder.

use rp2a03::{Instruction, Location, Operand, Rp2A03, StatusLocation, decode_bytes, encode_bytes};
use typed_isa_core::{
    AccessKind, ControlAction, ControlBoundary, InlineEncode, StaticSemantics, TypedIsa,
    UnplacedEncode,
};

#[path = "fixtures/opcodes.rs"]
mod opcodes;
use opcodes::*;

#[test]
fn every_source_selector_has_the_expected_form_status_and_exact_lowering() {
    for (opcode, (documented, expected_form)) in (0u8..=255).zip(SOURCE) {
        let source = [opcode, 0x92, 0xB4];
        let decoded = decode_bytes(&source)
            .unwrap_or_else(|error| panic!("source opcode ${opcode:02X}: {error}"));
        assert_eq!(decoded.form(), expected_form, "source opcode {opcode:02X}");
        assert_eq!(decoded.opcode_is_documented(), documented);
        let (operand, expected_len) = source_operand(expected_form.mode);
        let expected = Instruction::from_opcode(opcode, operand).unwrap();
        assert_eq!(decoded, expected, "operand of ${opcode:02X}");
        if documented {
            assert_eq!(
                Instruction::new(expected_form.mnemonic, expected_form.mode, operand),
                Ok(expected),
                "documented selector ${opcode:02X}"
            );
        }
        assert_eq!(
            decoded.encoded_len(),
            expected_len,
            "source opcode ${opcode:02X} has the wrong length"
        );
        assert_eq!(
            encode_bytes(&expected).unwrap(),
            source[..expected_len],
            "source opcode ${opcode:02X} did not lower to its exact selector"
        );
        let prefix = &source[..expected_len];
        assert_eq!(
            Rp2A03::encode_one(&expected, &0x8000).unwrap().as_slice(),
            prefix
        );
        Rp2A03::with_encoded(&expected, &0x8000, |b| assert_eq!(b, prefix)).unwrap();
        Rp2A03::with_unplaced(&expected, |b| assert_eq!(b, prefix)).unwrap();
        Rp2A03::with_decoded(&source, &0x8000, |op, bytes| {
            assert_eq!(op, expected);
            assert_eq!(bytes, prefix);
        })
        .unwrap();
    }
}

fn source_operand(mode: rp2a03::AddressingMode) -> (Operand, usize) {
    use rp2a03::AddressingMode::*;
    match mode {
        Implied | Accumulator => (Operand::None, 1),
        Immediate
        | ZeroPage
        | ZeroPageX
        | ZeroPageY
        | ZeroPageIndexedIndirectX
        | ZeroPageIndirectIndexedY => (Operand::Byte(0x92), 2),
        Relative => (Operand::Relative(-110), 2),
        Absolute | AbsoluteX | AbsoluteY | AbsoluteIndirect => (Operand::Word(0xB492), 3),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SourceFlowClass {
    Continue,
    ConditionalTransfer,
    Transfer,
    LinkedTransfer,
    Return,
    ExceptionReturn,
    Trap,
    Stop,
}

fn source_flow_class(opcode: u8) -> SourceFlowClass {
    match opcode {
        0x10 | 0x30 | 0x50 | 0x70 | 0x90 | 0xb0 | 0xd0 | 0xf0 => {
            SourceFlowClass::ConditionalTransfer
        }
        0x4c | 0x6c => SourceFlowClass::Transfer,
        0x20 => SourceFlowClass::LinkedTransfer,
        0x60 => SourceFlowClass::Return,
        0x40 => SourceFlowClass::ExceptionReturn,
        0x00 => SourceFlowClass::Trap,
        0x02 | 0x12 | 0x22 | 0x32 | 0x42 | 0x52 | 0x62 | 0x72 | 0x92 | 0xb2 | 0xd2 | 0xf2 => {
            SourceFlowClass::Stop
        }
        _ => SourceFlowClass::Continue,
    }
}

#[test]
fn every_source_selector_has_source_derived_static_semantics() {
    for (opcode, (_, expected_form)) in (0u8..=255).zip(SOURCE) {
        let source = [opcode, 0x41, 0x42];
        let instruction = decode_bytes(&source).unwrap();
        let semantics = Rp2A03::semantics(&instruction, &0x8000).unwrap();

        let actual_flow = match &semantics.control_flow.action {
            ControlAction::Continue => SourceFlowClass::Continue,
            ControlAction::Transfer { .. } if semantics.control_flow.fallthrough.is_some() => {
                SourceFlowClass::ConditionalTransfer
            }
            ControlAction::Transfer { .. } => SourceFlowClass::Transfer,
            ControlAction::LinkedTransfer { .. } => SourceFlowClass::LinkedTransfer,
            ControlAction::Return { .. } => SourceFlowClass::Return,
            ControlAction::ExceptionReturn { .. } => SourceFlowClass::ExceptionReturn,
            ControlAction::Boundary(ControlBoundary::Trap { .. }) => SourceFlowClass::Trap,
            ControlAction::Boundary(ControlBoundary::Stop { .. }) => SourceFlowClass::Stop,
            ControlAction::Boundary(
                ControlBoundary::Wait { .. } | ControlBoundary::ProfileExit { .. },
            ) => panic!("source opcode ${opcode:02X} has an impossible RP2A03 boundary"),
        };
        assert_eq!(
            actual_flow,
            source_flow_class(opcode),
            "source opcode ${opcode:02X} has the wrong flow class"
        );

        if source_form_accesses_data_memory(expected_form) {
            assert!(
                semantics
                    .location_accesses
                    .iter()
                    .any(|access| matches!(access.location, Location::Memory(_))),
                "source opcode ${opcode:02X} omits its data-memory access"
            );
        }
        let mnemonic = expected_form.mnemonic;
        for (kind, expected) in [
            (AccessKind::Read, source_status_reads(mnemonic)),
            (AccessKind::Write, source_status_writes(mnemonic)),
        ] {
            for &flag in STATUS {
                let present = semantics
                    .location_accesses
                    .iter()
                    .any(|a| a.kind == kind && a.location == Location::Status(flag));
                assert_eq!(
                    present,
                    expected.contains(&flag),
                    "source opcode ${opcode:02X} {kind:?} {flag:?}"
                );
            }
        }
    }
}

fn source_form_accesses_data_memory(form: rp2a03::InstructionForm) -> bool {
    use rp2a03::{AddressingMode::*, Mnemonic::*};
    let rp2a03::InstructionForm { mnemonic, mode } = form;
    if matches!(mnemonic, Jmp | Jsr) {
        return mode == AbsoluteIndirect;
    }
    !matches!(mode, Implied | Accumulator | Immediate | Relative)
}

const STATUS: &[StatusLocation] = {
    use StatusLocation::*;
    &[Negative, Overflow, Decimal, InterruptDisable, Zero, Carry]
};

fn source_status_reads(mnemonic: rp2a03::Mnemonic) -> &'static [StatusLocation] {
    use StatusLocation::*;
    use rp2a03::Mnemonic::*;
    match mnemonic {
        Adc | Sbc | Rol | Ror | Arr | Isc | Rla | Rra | Bcc | Bcs => &[Carry],
        Bmi | Bpl => &[Negative],
        Bvc | Bvs => &[Overflow],
        Beq | Bne => &[Zero],
        Brk | Php => STATUS,
        _ => &[],
    }
}

fn source_status_writes(mnemonic: rp2a03::Mnemonic) -> &'static [StatusLocation] {
    use StatusLocation::*;
    use rp2a03::Mnemonic::*;
    match mnemonic {
        Adc | Arr | Isc | Rra | Sbc => &[Negative, Overflow, Zero, Carry],
        Alr | Anc | Asl | Dcp | Lsr | Rla | Rol | Ror | Slo | Sre | Axs => &[Negative, Zero, Carry],
        And | Dec | Dex | Dey | Eor | Inc | Inx | Iny | Las | Lax | Lda | Ldx | Ldy | Ora | Pla
        | Tax | Tay | Tsx | Txa | Tya | Xaa => &[Negative, Zero],
        Bit => &[Negative, Overflow, Zero],
        Cmp | Cpx | Cpy => &[Negative, Zero, Carry],
        Clc | Sec => &[Carry],
        Cld | Sed => &[Decimal],
        Cli | Sei | Brk => &[InterruptDisable],
        Clv => &[Overflow],
        Plp | Rti => STATUS,
        _ => &[],
    }
}
