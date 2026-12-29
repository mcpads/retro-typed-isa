//! Compare architectural effects against independent instruction descriptions.
mod arm_words;
mod interrupts;
mod movem_words;
mod multiple;
#[path = "../rows.rs"]
mod rows;
mod stack;
mod superh;
mod vfpu;

use rows::Rows;
use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};

// Width zero denotes a register that has no separate width in this projection.
// Normalize sets only. Distinct memory transactions retain their multiplicity.
fn fact<L>(access: &LocationAccess<L>, role: u32, bytes: u8) -> u32 {
    assert!(bytes < 16);
    (role << 6)
        | (u32::from(bytes) << 2)
        | (u32::from(access.occurrence == AccessOccurrence::Conditional) << 1)
        | u32::from(access.kind == AccessKind::Write)
}

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    stack::compare(&mut rows);
    superh::compare(&mut rows);
    movem_words::compare(&mut rows);
    multiple::compare(&mut rows);
    interrupts::compare(&mut rows);
    vfpu::compare(&mut rows);
    arm_words::compare(&mut rows);
    rows.finish("effects");
}
