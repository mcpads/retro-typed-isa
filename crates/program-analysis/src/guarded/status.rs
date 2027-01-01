//! MOS MCS6500 §§4.1–4.2, W65C816 table 5-5 and SH-2 §6 / SH-4 §9.
//! Control flags have separate assignments even when they are omitted
//! from the user's register list. An aliasing status write without a
//! recognized result gives both values for every flag it may replace.

use super::Guard;
#[cfg(any(
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "w65c816"
))]
use crate::profiles::compare_flags;
use typed_isa_core::ProfileSemantics;

#[cfg(any(
    feature = "m68000-core",
    feature = "tlcs900h",
    feature = "z80-core",
    feature = "sm83-core",
    feature = "v810",
    feature = "v30",
    feature = "i386"
))]
pub(super) fn bit<L: PartialEq>(bits: &[(L, u8)], flags: u8, l: &L) -> Option<u32> {
    bits.iter()
        .find(|(r, _)| r == l)
        .map(|(_, mask)| u32::from(flags & mask != 0))
}

pub(super) fn status<S: Guard>(
    ins: &S::Instruction,
    point: &S::AnalysisPoint,
    facts: &ProfileSemantics<S>,
    flags: u8,
    read: impl Fn(&S::Location) -> Option<u32> + Copy,
    bits: &[(S::Location, u8)],
) -> u32 {
    let mut defined = 0;
    let mut ones = 0;
    for (location, bit) in bits {
        let result = if facts.may_write::<S>(location) {
            S::written(ins, point, facts, flags, location, read)
        } else {
            S::flag_value(flags, location)
        };
        if let Some(known @ 0..=1) = result {
            defined |= bit;
            if known == 1 {
                ones |= bit;
            }
        }
    }
    matching(S::ENTRY, defined, ones)
}

pub(super) fn matching(domain: u32, defined: u8, ones: u8) -> u32 {
    let mut set = 0;
    for n in super::assignments(domain) {
        if n & defined == ones {
            set |= 1 << n;
        }
    }
    set
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
macro_rules! superh {
    ($isa:ident, $reg:ident, $test:ident, $($cpu:ident),+) => {$(
        impl Guard for $isa::$cpu {
            const ENTRY: u32 = 0b11;

            fn scratch_location(location: &Self::Location) -> bool {
                // SR and FPSCR can change the banks of subsequent instructions.
                (matches!(location, $isa::Location::$reg(_)) && <Self as crate::RegisterProfile>::tracks(location))
                    || Self::flag_value(0, location).is_some()
            }

            fn flag_value(flags: u8, location: &Self::Location) -> Option<u32> {
                (*location == $isa::Location::SrField($isa::SrField::T)).then_some(u32::from(flags))
            }

            fn taken(ins: &Self::Instruction, flags: u8) -> Option<bool> {
                compare_flags::$test(ins, Some(u32::from(flags)))
            }

            fn next_flags(
                ins: &Self::Instruction,
                point: &Self::AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                read: impl Fn(&Self::Location) -> Option<u32> + Copy,
            ) -> u32 {
                status::<Self>(ins, point, facts, flags, read, &[($isa::Location::SrField($isa::SrField::T), 1)])
            }
        }
    )+};
}

#[cfg(feature = "sh2-core")]
superh!(sh2, Register, sh2_taken, Sh2);
#[cfg(feature = "sh4-core")]
superh!(
    sh4, General, sh4_taken, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1
);

#[cfg(feature = "w65c816")]
fn wdc_value(l: &w65c816::Location, n: u32) -> bool {
    use w65c816::{AccumulatorView::*, Location::*, RegisterLocation::*, Width::*};
    match l {
        Status(_) => n <= 1,
        Register(
            Accumulator(Low | High) | X(Eight) | Y(Eight) | XHigh | YHigh | DataBank | ProgramBank,
        ) => n <= 0xff,
        Register(Accumulator(Full) | X(Sixteen) | Y(Sixteen) | DirectPage | StackPointer) => {
            n <= 0xffff
        }
        Memory(_) => false,
    }
}

#[cfg(feature = "huc6280")]
fn hu_value(l: &huc6280::Location, n: u32) -> bool {
    use huc6280::Location::*;
    match l {
        Register(_) | MemoryPageRegister(0..=7) => n <= 0xff,
        Status(_) => n <= 1,
        _ => false,
    }
}

#[cfg(feature = "rp2a03")]
fn rp_value(l: &rp2a03::Location, n: u32) -> bool {
    match l {
        rp2a03::Location::Register(_) => n <= 0xff,
        rp2a03::Location::Status(_) => n <= 1,
        rp2a03::Location::Memory(_) => false,
    }
}

#[cfg(any(feature = "rp2a03", feature = "w65c816", feature = "huc6280"))]
macro_rules! mos_context {
    (huc6280) => {
        fn fixed_context(
            location: &Self::Location,
            before: &Self::AnalysisPoint,
            after: &Self::AnalysisPoint,
        ) -> bool {
            use huc6280::{Location, StatusLocation, TState};
            matches!(location, Location::Status(StatusLocation::MemoryOperation))
                && before.t_state == TState::Clear
                && after.t_state == TState::Clear
        }
    };
    ($other:ident) => {};
}

#[cfg(any(feature = "rp2a03", feature = "w65c816", feature = "huc6280"))]
macro_rules! mos {
    ($isa:ident, $test:ident, $fits:ident, $mnemonic:expr, $($cpu:ident),+) => {$(
        impl Guard for $isa::$cpu {
            mos_context!($isa);

            fn fits_value(l: &Self::Location, n: u32) -> bool {
                $fits(l, n)
            }

            fn scratch_location(location: &Self::Location) -> bool {
                // In particular, M/X/E may change the next instruction's width.
                matches!(location, $isa::Location::Register(_))
                    || Self::flag_value(0, location).is_some()
            }

            fn flag_value(flags: u8, location: &Self::Location) -> Option<u32> {
                use $isa::StatusLocation::*;
                let $isa::Location::Status(flag) = location else { return None };
                let bit = match flag {
                    Negative => 8,
                    Zero => 4,
                    Carry => 2,
                    Overflow => 1,
                    _ => return None,
                };
                Some(u32::from(flags & bit != 0))
            }

            fn taken(ins: &Self::Instruction, flags: u8) -> Option<bool> {
                compare_flags::$test($mnemonic(ins), |flag| Self::flag_value(flags, &$isa::Location::Status(flag)))
            }

            fn next_flags(
                ins: &Self::Instruction,
                point: &Self::AnalysisPoint,
                facts: &ProfileSemantics<Self>,
                flags: u8,
                read: impl Fn(&Self::Location) -> Option<u32> + Copy,
            ) -> u32 {
                use $isa::{Location::Status, StatusLocation::*};
                status::<Self>(ins, point, facts, flags, read, &[
                    (Status(Negative), 8),
                    (Status(Zero), 4),
                    (Status(Carry), 2),
                    (Status(Overflow), 1),
                ])
            }
        }
    )+};
}

#[cfg(feature = "huc6280")]
mos!(
    huc6280,
    hu_taken,
    hu_value,
    |i: &::huc6280::Instruction| i.mnemonic(),
    HuC6280
);
#[cfg(feature = "rp2a03")]
mos!(
    rp2a03,
    rp_taken,
    rp_value,
    |i: &rp2a03::Instruction| i.mnemonic(),
    Rp2A03
);
#[cfg(feature = "w65c816")]
mos!(
    w65c816,
    wdc_taken,
    wdc_value,
    |i: &w65c816::Instruction| i.mnemonic,
    W65C816M8X8,
    W65C816M8X16,
    W65C816M16X8,
    W65C816M16X16
);
