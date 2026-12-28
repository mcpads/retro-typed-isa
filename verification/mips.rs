//! Exercise each 32-bit MIPS encoding at a jump-region boundary.
//! Every profile constructs its expected instruction from manual fields.
//! Use the region of the instruction after the jump.
use super::check;

pub(super) const PC: u32 = 0x8fff_fffc;
const NEXT: u32 = 0x9000_0000;

pub(super) fn relative(low: u16) -> u32 {
    NEXT.wrapping_add_signed(i32::from(low as i16) * 4)
}

fn jump(word: u32) -> u32 {
    NEXT + (word % (1 << 26)) * 4
}

pub(super) fn primary(op: u32, full: bool, mut verify: impl FnMut(u32, u32, u32, u16)) {
    for s in 0..32 {
        for t in 0..32 {
            let prefix = op << 26 | s << 21 | t << 16;
            let visit = |low| verify(prefix | u32::from(low), s, t, low);
            if full || (s == 0 && t == 31) {
                (0..=u16::MAX).for_each(visit);
            } else {
                [0, 1, 2, 3, 4, 0x3f, 0x800, 0x7fff, 0x8000, 0xfffe, 0xffff]
                    .into_iter()
                    .for_each(visit);
            }
        }
    }
}

#[path = "mips/psx.rs"]
mod psx;
pub(crate) use psx::psx;

#[path = "mips/vr4300.rs"]
mod vr4300;
pub(crate) use vr4300::vr4300;

#[path = "mips/ee.rs"]
mod ee;
pub(crate) use ee::ee;

#[path = "mips/vfpu.rs"]
mod vfpu;
pub(crate) use vfpu::vfpu;

#[path = "mips/allegrex.rs"]
mod allegrex;
pub(crate) use allegrex::cpu as allegrex;
