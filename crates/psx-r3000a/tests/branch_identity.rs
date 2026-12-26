//! IDT R30xx Appendix A. The link write precedes the branch decision.
use psx_r3000a::{Location, PsxR3000A, Register};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction as A, ControlTarget::Direct, DelaySlotExecution,
    StaticSemantics,
};

#[test]
fn equality_and_zero_sign_have_only_one_successor_but_keep_the_slot() {
    let transfer = A::Transfer {
        target: Direct(0x1010),
    };
    for (word, taken, link) in [
        (0x1108_0003u32, true, false),
        (0x1508_0003, false, false), // BEQ/BNE t0,t0
        (0x1800_0003, true, false),
        (0x1c00_0003, false, false), // BLEZ/BGTZ zero
        (0x0410_0003, false, true),
        (0x0411_0003, true, true), // BLTZAL/BGEZAL zero
    ] {
        let (_, f) = PsxR3000A::decode_with_semantics(&word.to_le_bytes(), &0x1000).unwrap();
        let flow = f.control_flow;
        assert_eq!(
            flow.action,
            if !taken {
                A::Continue
            } else if link {
                A::LinkedTransfer {
                    target: Direct(0x1010),
                    return_site: 0x1008,
                }
            } else {
                transfer.clone()
            },
            "{word:08x}"
        );
        assert_eq!(flow.fallthrough, (!taken).then_some(0x1008));
        let slot = flow.delay_slot.unwrap();
        assert_eq!(
            (slot.point, slot.execution),
            (0x1004, DelaySlotExecution::Always)
        );
        assert_eq!(
            f.location_accesses
                .iter()
                .any(|a| a.location == Location::Gpr(Register::RA)
                    && a.kind == AccessKind::Write
                    && a.occurrence == AccessOccurrence::Always),
            link
        );
    }
}
