use super::*;
use typed_isa_core::DelaySlot;

#[kani::proof]
fn complete_padding() {
    let extent: usize = kani::any();
    let used: usize = kani::any();
    let width = match kani::any::<u8>() {
        0 => 1,
        1 => 2,
        _ => 4,
    };
    let count = padding(extent, used, width);
    let fits = extent >= used && (extent & (width - 1)) == (used & (width - 1));
    assert_eq!(count.is_some(), fits);
    if let Some(n) = count {
        assert_eq!(used as u128 + (n as u128) * (width as u128), extent as u128);
    }
}

#[kani::proof]
fn slot_position() {
    let pc: u32 = kani::any();
    let point: u32 = kani::any();
    let present: bool = kani::any();
    let delayed: bool = kani::any();
    let kind: u8 = kani::any();
    let slot = present.then_some(DelaySlot {
        point,
        execution: match kind {
            0 => DelaySlotExecution::Always,
            1 => DelaySlotExecution::WhenTransferOccurs,
            _ => DelaySlotExecution::WhenFallthroughOccurs,
        },
    });
    let ok = |bytes: u64| {
        if delayed {
            present && kind == 0 && u64::from(point) == u64::from(pc) + bytes
        } else {
            !present
        }
    };
    assert_eq!(slot_matches::<sh2::Sh2>(&pc, 2, &slot, delayed), ok(2));
    assert_eq!(
        slot_matches::<psx_r3000a::PsxR3000A>(&pc, 4, &slot, delayed),
        ok(4)
    );
}
