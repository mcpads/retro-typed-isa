//! ARM DDI 0100I A2.4. User and System share a register file.
use arm7tdmi::ProcessorMode::{self, *};

pub const MODES: [(u32, ProcessorMode); 7] = [
    (0x10, User),
    (0x11, Fiq),
    (0x12, Irq),
    (0x13, Supervisor),
    (0x17, Abort),
    (0x1b, Undefined),
    (0x1f, System),
];

pub fn shared(a: ProcessorMode, b: ProcessorMode, r: u8) -> bool {
    a == b
        || matches!((a, b), (User, System) | (System, User))
        || r < 8
        || r == 15
        || (r < 13 && a != Fiq && b != Fiq)
}
