//! EE Core User's Manual v6 Table 3-1, EE Core Instruction Set
//! Manual v6 ch. 4 and §7.3. Select the dedicated names for COP0
//! register 24/25 even when their low selector bits are all zero.
use super::{
    Form::{self, *},
    G, O, v,
};

fn register(n: u16) -> Option<v::SystemControlRegister> {
    use v::SystemControlRegister::*;
    Some(match n {
        0 => Index,
        1 => Random,
        2 => EntryLow0,
        3 => EntryLow1,
        4 => Context,
        5 => PageMask,
        6 => Wired,
        8 => BadVirtualAddress,
        9 => Count,
        10 => EntryHigh,
        11 => Compare,
        12 => Status,
        13 => Cause,
        14 => ExceptionProgramCounter,
        15 => ProcessorRevision,
        16 => Config,
        23 => BadPhysicalAddress,
        28 => TagLow,
        29 => TagHigh,
        30 => ErrorExceptionProgramCounter,
        _ => return None,
    })
}

pub(super) fn cop0(s: u32, t: u32, low: u16) -> Option<(Form, O)> {
    let general = G::new(t as u8).unwrap();
    if s == 8 && t < 4 {
        return Some((
            [Bc0f, Bc0t, Bc0fl, Bc0tl][t as usize],
            O::Branch {
                target: super::relative(low),
            },
        ));
    }
    if s == 16 && t == 0 {
        let op = match low {
            1 => Tlbr,
            2 => Tlbwi,
            6 => Tlbwr,
            8 => Tlbp,
            24 => Eret,
            56 => Ei,
            57 => Di,
            _ => return None,
        };
        return Some((op, O::None));
    }
    if !matches!(s, 0 | 4) {
        return None;
    }
    let write = s == 4;
    Some(match (low / 2048, low % 2048) {
        (24, sel) => {
            let (read_form, write_form) = match sel {
                0 => (Mfbpc, Mtbpc),
                2 => (Mfiab, Mtiab),
                3 => (Mfiabm, Mtiabm),
                4 => (Mfdab, Mtdab),
                5 => (Mfdabm, Mtdabm),
                6 => (Mfdvb, Mtdvb),
                7 => (Mfdvbm, Mtdvbm),
                _ => return None,
            };
            if write {
                (write_form, O::GeneralSource { source: general })
            } else {
                (
                    read_form,
                    O::GeneralDestination {
                        destination: general,
                    },
                )
            }
        }
        (25, sel @ (0 | 1 | 3)) => {
            let form = match (sel, write) {
                (0, false) => Mfps,
                (0, true) => Mtps,
                (_, false) => Mfpc,
                (_, true) => Mtpc,
            };
            let counter = v::PerformanceCounter::new((sel / 2) as u8).unwrap();
            (form, O::Performance { general, counter })
        }
        (n, 0) => (
            if write { Mtc0 } else { Mfc0 },
            O::SystemControl {
                general,
                control: register(n)?,
            },
        ),
        _ => return None,
    })
}

pub(super) fn cache(operation: u32) -> Option<Form> {
    Some(match operation {
        0 => CacheIxltg,
        1 => CacheIxldt,
        2 => CacheBxlbt,
        4 => CacheIxstg,
        5 => CacheIxsdt,
        6 => CacheBxsbt,
        7 => CacheIxin,
        10 => CacheBhinbt,
        11 => CacheIhin,
        12 => CacheBfh,
        14 => CacheIfl,
        16 => CacheDxltg,
        17 => CacheDxldt,
        18 => CacheDxstg,
        19 => CacheDxsdt,
        20 => CacheDxwbin,
        22 => CacheDxin,
        24 => CacheDhwbin,
        26 => CacheDhin,
        28 => CacheDhwoin,
        _ => return None,
    })
}
