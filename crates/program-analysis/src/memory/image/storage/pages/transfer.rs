//! A HuC6280 transfer is a single graph node. Its logical accesses
//! cover the whole block including temporary stack events.

use super::{
    AccessKind, ByteSpan, HuC6280, Location, MappedImage, PageAccess, PageImageError, Policy,
    Reason, Register, StackPointer, Violation,
};
use crate::{
    alignment::Error,
    memory::block::{Block, Event, Phase},
};
use ::huc6280::{Instruction, Operand};

pub(super) fn is_transfer(op: &Instruction) -> bool {
    matches!(op.operand(), Operand::BlockTransfer { .. })
}

// The six temporary accesses move together, modulo the 256-byte stack.
// No other bytes depend on S.
fn rebase_stack(mut event: Event, origin: u8, stack: u8) -> Event {
    let low = event.access.bytes.first() as u8;
    let offset = low.wrapping_add(stack.wrapping_sub(origin));
    event.access.bytes = ByteSpan::new(0x2100 | u32::from(offset), 1).expect("stack byte");
    event
}

impl MappedImage<'_, HuC6280> {
    pub(super) fn check_transfer<'v>(
        &self,
        input: usize,
        op: &Instruction,
        read: impl Fn(&Location) -> Option<&'v [u32]>,
        bus: &Policy<'_>,
        mut visit: impl FnMut(PageAccess) -> Result<(), PageImageError>,
    ) -> Result<(), PageImageError> {
        let invalid = |error| Violation::Operand {
            input,
            operand: 0,
            kind: AccessKind::Write,
            reason: Reason::Address(error),
        };
        let (first, rest) = read(&Register(StackPointer))
            .and_then(|set| set.split_first())
            .ok_or_else(|| invalid(Error::Unresolved))?;
        let stack = |s| u8::try_from(s).map_err(|_| invalid(Error::InvalidLayout));
        let origin = stack(*first)?;
        let block = Block::huc6280(op, origin).map_err(invalid)?;
        for (operand, event) in block.events().enumerate() {
            let mut check = |event: Event| -> Result<(), PageImageError> {
                let access = event.access;
                self.policy
                    .check(access)
                    .map_err(|reason| Violation::Operand {
                        input,
                        operand,
                        kind: access.kind,
                        reason,
                    })?;
                if access.kind == AccessKind::Write {
                    self.image.check_write(input, operand, access.bytes)?;
                }
                self.check_access(
                    (input, operand),
                    access,
                    event.occurrence,
                    &read,
                    bus,
                    &mut visit,
                )
            };
            check(event)?;
            // Joined alternatives can lose correlations. Check all possible
            // S × MPR1 pairs, but stream the payload only once.
            if !matches!(event.phase, Phase::Payload(_)) {
                for &s in rest {
                    check(rebase_stack(event, origin, stack(s)?))?;
                }
            }
        }
        Ok(())
    }
}

// Hudson Hardware Manual §§2.1–2.2: three stack slots, wrapping within
// the stack page, translated by MPR1. Each push and its corresponding
// pull must refer to the same slot at every possible incoming S.
#[cfg(kani)]
#[kani::proof]
fn joined_stack_slot_on_bus() {
    use crate::{alignment::Access, memory::block::Saved};
    use typed_isa_core::AccessOccurrence;

    let origin: u8 = kani::any();
    let stack: u8 = kani::any();
    let bank: u8 = kani::any();
    let slot: u8 = kani::any();
    kani::assume(slot < 3);
    let reg = match slot {
        0 => Saved::Y,
        1 => Saved::A,
        _ => Saved::X,
    };
    let (phase, kind) = if kani::any() {
        (Phase::Save(reg), AccessKind::Write)
    } else {
        (Phase::Restore(reg), AccessKind::Read)
    };
    let offset = |s: u8| (u32::from(s) + 256 - u32::from(slot)) % 256;
    let original = Event {
        phase,
        access: Access {
            kind,
            bytes: ByteSpan::new(0x2100 + offset(origin), 1).unwrap(),
        },
        occurrence: AccessOccurrence::Always,
    };
    let next = rebase_stack(original, origin, stack);
    assert_eq!(next.phase, phase);
    assert_eq!(next.access.kind, kind);
    assert_eq!(next.occurrence, AccessOccurrence::Always);
    let piece = PageAccess::new(0, next.access.bytes, bank, kind, next.occurrence);
    let logical = 0x2100 + offset(stack);
    let bus = u32::from(bank) * 8192 + 256 + offset(stack);
    assert_eq!(piece.logical.first(), logical);
    assert_eq!(piece.logical.last(), logical);
    assert_eq!(piece.bus.first(), bus);
    assert_eq!(piece.bus.last(), bus);
}
