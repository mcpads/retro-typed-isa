//! NEC 16-bit V Series, POLL p. 117, BUSLOCK p. 47.
use typed_isa_core::{ControlAction, ControlBoundary, StaticSemantics};
use v30::{AnalysisPoint, Assembler, CodeLocation, Instruction, InterruptState, V30};

const PC: CodeLocation = CodeLocation {
    seg: 0x400,
    off: 0x40,
};
const AT: AnalysisPoint = AnalysisPoint::new(PC, InterruptState::Unknown);

#[test]
fn buslock_must_not_immediately_precede_poll() {
    let i = Instruction::BusLock(Box::new(Instruction::Wait));
    // Preserve the wire representation so old images can be diagnosed.
    assert_eq!(v30::decode_bytes(&[0xf0, 0x9b]).unwrap().instruction, i);
    assert_eq!(v30::encode_bytes(&i).unwrap(), [0xf0, 0x9b]);
    let mut a = Assembler::new();
    a.emit(i.clone());
    use v30::SemanticError::BusLockBeforePoll;
    assert_eq!(V30::semantics(&i, &AT), Err(BusLockBeforePoll));
    for n in 1..=15 {
        let mut bytes = vec![0xf0; n];
        bytes.push(0x9b);
        assert!(matches!(
            V30::decode_with_semantics(&bytes, &AT),
            Err(typed_isa_core::SourceSemanticsError::Semantics(
                BusLockBeforePoll
            ))
        ));
    }
    assert_eq!(
        v30::verify_placed_program(&[0xf0, 0x9b], PC),
        Err(v30::ProgramVerificationError::Semantics {
            location: PC,
            source: BusLockBeforePoll
        })
    );
    assert_eq!(
        a.assemble(PC),
        Err(v30::AssemblerError::Semantics(BusLockBeforePoll))
    );
}

#[test]
fn another_instruction_consumes_the_lock() {
    let bytes = [0xf0, 0x90, 0x9b];
    let p = v30::verify_placed_program(&bytes, PC).unwrap();
    assert_eq!(p.len(), 2);
    assert_eq!(p[1].instruction, Instruction::Wait);
    let ControlAction::Boundary(ControlBoundary::Wait { resume, .. }) = p[1].control_flow.action
    else {
        panic!()
    };
    assert_eq!(resume.location.off, 0x43);
}
