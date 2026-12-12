use typed_isa_core::{ControlAction, ControlBoundary, ControlTarget};

#[test]
fn direct_handlers_and_profile_exits_are_not_ordinary_branches() {
    let target = Some(ControlTarget::<_, ()>::Direct(0x1000_u32));
    for boundary in [
        ControlBoundary::Trap {
            kind: (),
            target: target.clone(),
            resume: Some(4),
        },
        ControlBoundary::ProfileExit { kind: (), target },
    ] {
        assert!(
            ControlAction::Boundary(boundary)
                .direct_transfer()
                .is_none()
        );
    }
}
