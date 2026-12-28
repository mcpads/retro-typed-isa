//! Relative branches in variable-length encodings.
mod classic;
mod conditions;
mod control;
mod x86;

use typed_isa_core::{ControlAction, ControlFlow, ControlTarget};

fn branch<P: Eq, I, B>(flow: ControlFlow<P, I, B>, target: P, next: Option<P>, link: Option<P>) {
    assert!(flow.fallthrough == next);
    assert!(flow.delay_slot.is_none());
    match flow.action {
        ControlAction::Transfer {
            target: ControlTarget::Direct(t),
        } => {
            assert!(link.is_none());
            assert!(t == target);
        }
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(t),
            return_site,
        } => {
            assert!(Some(return_site) == link);
            assert!(t == target);
        }
        _ => panic!("expected a direct relative transfer"),
    }
}
