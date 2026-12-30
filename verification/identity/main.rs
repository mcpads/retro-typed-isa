//! Compare independently specified byte strings and instruction values.
#[cfg(feature = "controls")]
#[path = "../controls/codec.rs"]
mod controls;
#[path = "../pair.rs"]
mod pair;
#[cfg(feature = "controls")]
mod swaps;
#[cfg(feature = "controls")]
use controls::check;
#[cfg(not(feature = "controls"))]
use pair::check;

mod arm;
mod game_boy;
mod inline;
mod intel;
mod m68k;
mod mips_fields;
mod mips_float;
mod mos;
mod nec;
mod powerpc;
mod ps2;
mod ps2_mmi;
mod psx;
mod superh;
mod tlcs;
mod v810;
mod vfpu;
mod zilog;
