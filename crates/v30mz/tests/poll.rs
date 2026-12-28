//! NEC A13761EJ1V0UM00 pp. 14–16, 20, 80. The MZ leaves BUSLOCKB
//! high for a non-transfer. POLL still consumes the physical prefix run.
use typed_isa_core::{ControlAction, ControlBoundary, StaticSemantics};
use v30mz::{
    AnalysisPoint, Assembler, CodeLocation, Instruction, InterruptState, Location, V30Mz,
    VSeriesInstruction as Op,
};

#[test]
fn buslock_is_inert_on_mz_poll_and_resume_preserves_extent() {
    let origin = CodeLocation {
        seg: 0x2000,
        off: 0xfff0,
    };
    let at = AnalysisPoint::new(origin, InterruptState::EnableAfterNextInstruction);
    let locked = Instruction::new(Op::BusLock(Box::new(Op::Wait))).unwrap();
    let mut a = Assembler::new();
    a.emit(locked.clone())
        .label("after")
        .emit(Instruction::new(Op::Nop).unwrap());
    let p = a.assemble(origin).unwrap();
    assert_eq!(p.bytes(), [0xf0, 0x9b, 0x90]);
    assert_eq!(p.label_location("after").unwrap().off, 0xfff2);
    let typed = V30Mz::semantics(&locked, &at).unwrap();
    for n in 1..=7 {
        let mut src = vec![0xf0; n];
        src.extend([0x9b, 0x90]);
        let (d, f) = V30Mz::decode_with_semantics(&src, &at).unwrap();
        assert_eq!(d.instruction(), &locked);
        assert_eq!(d.source().as_slice(), &src[..=n]);
        assert!(
            f.location_accesses
                .iter()
                .all(|a| a.location != Location::BusLock)
        );
        if n == 1 {
            assert_eq!(typed, f);
        }
        let ControlAction::Boundary(ControlBoundary::Wait { resume, .. }) = f.control_flow.action
        else {
            panic!()
        };
        assert_eq!(resume.location.off, 0xfff1 + n as u16);
        assert_eq!(resume.interrupt_state, InterruptState::Enabled);
    }
}
