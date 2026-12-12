//! WDC W65C816S, sections 2.7 and 7.8 and the processor vector table.
//! https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf

use typed_isa_core::{
    ControlAction, ControlBoundary, ControlTarget, Destination, EdgeKind, SequenceError,
    StaticSemantics,
};
use w65c816::{
    AnalysisPoint, Assembler, CodeLocation, CpuMode, IndirectTarget, Instruction, Location,
    RegisterLocation, SemanticError, W65C816M8X8, W65C816M16X16, WidthState, decode_bytes,
    semantics_at,
};

const ORIGIN: CodeLocation = CodeLocation::new(0x80, 0x8000);

fn instruction(bytes: &[u8]) -> Instruction {
    decode_bytes(bytes, WidthState::M16_X16)
        .unwrap()
        .instruction
}

#[test]
fn identical_bytes_keep_distinct_native_and_emulation_vectors() {
    let brk = instruction(&[0, 0]);
    let mut asm = Assembler::new();
    asm.emit(brk);
    let native = asm.assemble(ORIGIN, CpuMode::NATIVE_M8_X8).unwrap();
    let emulation = asm.assemble(ORIGIN, CpuMode::Emulation).unwrap();
    assert_eq!(native.bytes(), emulation.bytes());
    assert_eq!(
        native.instruction_width_states(),
        emulation.instruction_width_states()
    );
    for (program, mode, expected) in [
        (native, CpuMode::NATIVE_M8_X8, 0xffe6),
        (emulation, CpuMode::Emulation, 0xfffe),
    ] {
        let (span, actual) = program.instructions_with_modes().next().unwrap();
        assert_eq!(actual, mode);
        let facts = semantics_at(&span.instruction, span.location, actual).unwrap();
        assert_eq!(
            facts,
            W65C816M8X8::semantics(&span.instruction, &AnalysisPoint::new(ORIGIN, mode)).unwrap()
        );
        let ControlAction::Boundary(ControlBoundary::Trap {
            target: Some(ControlTarget::Indirect(IndirectTarget::Vector { vector, .. })),
            ..
        }) = facts.control_flow.action
        else {
            panic!("BRK must dispatch through a vector");
        };
        assert_eq!(vector, expected);
    }
}

#[test]
fn mixed_width_lowering_tracks_transitions_without_joining_through_data_or_assumptions() {
    use CpuMode as M;
    let mut asm = Assembler::new();
    asm.emit(instruction(&[0xe2, 0x20])) // M8/X16
        .emit(instruction(&[0xe2, 0x10])) // M8/X8
        .emit(instruction(&[0xc2, 0x20])) // M16/X8
        .emit(instruction(&[0xc2, 0x10])) // M16/X16
        .data([0xea])
        .emit(instruction(&[0xfb])) // XCE makes the successor mode unknown.
        .assume_mode(M::Emulation)
        .emit(instruction(&[0xea]));
    let program = asm.assemble(ORIGIN, M::NATIVE_M16_X16).unwrap();
    assert_eq!(
        program.instruction_modes(),
        [
            M::NATIVE_M16_X16,
            M::NATIVE_M8_X16,
            M::NATIVE_M8_X8,
            M::NATIVE_M16_X8,
            M::NATIVE_M16_X16,
            M::Emulation
        ]
    );
    let sequence = program.analyze().unwrap();
    assert_eq!(sequence.basic_blocks(), [0..4, 4..5, 5..6]);
    for (index, (span, mode)) in program.instructions_with_modes().enumerate() {
        assert_eq!(
            sequence.instructions()[index].point,
            AnalysisPoint::new(span.location, mode)
        );
        assert_eq!(
            program.instruction_width_states()[index].widths,
            mode.widths()
        );
    }
    assert_eq!(sequence.edges()[3].destination, Destination::External);
    assert_eq!(
        sequence.edges()[4].destination,
        Destination::ContextMismatch(5)
    );
    assert_eq!(sequence.edges()[4].target.mode(), None);
    assert!(sequence.may_write::<W65C816M16X16>(&Location::Register(RegisterLocation::XHigh)));
    assert!(sequence.direct_transfers().next().is_none());
}

#[test]
fn address_identity_preserves_banks_and_rejects_ambiguous_or_invalid_entries() {
    let nop = instruction(&[0xea]);
    let at = AnalysisPoint::new(ORIGIN, CpuMode::NATIVE_M8_X8);
    let other = AnalysisPoint::new(CodeLocation::new(0x81, 0x8000), CpuMode::NATIVE_M8_X8);
    let code = W65C816M8X8::analyze_sequence([(at, &nop), (other, &nop)]).unwrap();
    assert_eq!(code.basic_blocks(), [0..1, 1..2]);
    let alternate = AnalysisPoint::new(ORIGIN, CpuMode::Emulation);
    assert!(matches!(
        W65C816M8X8::analyze_sequence([(at, &nop), (alternate, &nop)]),
        Err(SequenceError::DuplicateLocation {
            first: 0,
            second: 1
        })
    ));
    let invalid = AnalysisPoint::new(CodeLocation::new(0x80, 0x8001), CpuMode::NATIVE_M16_X16);
    assert!(matches!(
        W65C816M8X8::analyze_sequence([(at, &nop), (invalid, &nop)]),
        Err(SequenceError::Semantics {
            index: 1,
            source: SemanticError::ProfileWidthMismatch { .. }
        })
    ));
    let program = Assembler::new()
        .emit(nop)
        .assemble(CodeLocation::new(0x80, 0xffff), CpuMode::Emulation)
        .unwrap();
    assert!(matches!(
        program.analyze(),
        Err(SequenceError::Semantics {
            index: 0,
            source: SemanticError::CrossesProgramBank { .. }
        })
    ));
}

#[test]
fn wait_resume_and_stop_are_not_direct_transfers() {
    let code = Assembler::new()
        .emit(instruction(&[0xcb]))
        .emit(instruction(&[0xdb]))
        .assemble(ORIGIN, CpuMode::NATIVE_M16_X16)
        .unwrap()
        .analyze()
        .unwrap();
    assert_eq!(code.control_boundaries().count(), 2);
    assert_eq!(code.edges().len(), 1);
    assert_eq!(code.edges()[0].kind, EdgeKind::Resume);
    assert_eq!(code.edges()[0].destination, Destination::Internal(1));
    assert_eq!(code.direct_transfers().count(), 0);
}

#[test]
fn declared_entry_without_a_local_branch_starts_a_block() {
    let mode = CpuMode::NATIVE_M16_X16;
    let program = Assembler::new()
        .emit(instruction(&[0xea]))
        .label("entry")
        .emit(instruction(&[0xe2, 0x20]))
        .label("body")
        .emit(instruction(&[0xea]))
        .declare_entry_modes("entry", [mode, CpuMode::NATIVE_M8_X16], "body")
        .assemble(ORIGIN, mode)
        .unwrap();
    assert_eq!(program.analyze().unwrap().basic_blocks(), [0..1, 1..3]);
}
