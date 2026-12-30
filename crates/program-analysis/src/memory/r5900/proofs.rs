//! EE Instruction Set Manual v6.0. Widen before reducing a virtual address,
//! calculate merge endpoints by division, and check a complete 64-bit sum.
use super::*;
use crate::RegisterProfile;
use ::r5900::{AnalysisPoint, GeneralRegister as R, GeneralStorage, MemoryAddress};
use typed_isa_core::ByteSelection as B;

fn address(base: u32, displacement: i16) -> u32 {
    (i64::from(base) + i64::from(displacement)).rem_euclid(1 << 32) as u32
}

#[kani::proof]
fn little_endian_merge() {
    let (left, double): (bool, bool) = kani::any();
    let (base, offset): (u32, i16) = kani::any();
    let width = if double { 8 } else { 4 };
    let m = MemoryLocation {
        address: MemoryAddress {
            base: R::A0,
            offset,
        },
        width: MemoryWidth::Merge(width),
        selection: if left {
            B::Through { element_bytes: 1 }
        } else {
            B::From { element_bytes: 1 }
        },
    };
    let bytes = span(m, |l| match l {
        L::General(GeneralStorage {
            register: R::A0,
            byte_offset: 0,
            byte_len: 4,
        }) => Some(base),
        _ => None,
    })
    .unwrap();
    let ea = address(base, offset);
    let size = u32::from(width);
    let first = (ea / size) * size;
    let last = first + (size - 1);
    assert_eq!(bytes.first(), if left { first } else { ea });
    assert_eq!(bytes.last(), if left { ea } else { last });
    assert_eq!(span(m, |_| None), Err(Error::Unresolved));
}

#[kani::proof]
fn ee_and_cop2_quadwords() {
    let (value, offset): (u32, i16) = kani::any();
    let (ee, zero): (bool, bool) = kani::any();
    let base = if zero { R::ZERO } else { R::T0 };
    let m = MemoryLocation {
        address: MemoryAddress { base, offset },
        width: MemoryWidth::Known(16),
        selection: if ee { B::Aligned } else { B::Contiguous },
    };
    // Even an adversarial nonzero reading cannot redefine GPR[0].
    let actual = span(m, |_| Some(value));
    let ea = address(if zero { 0 } else { value }, offset);
    if ee || ea % 16 == 0 {
        let b = actual.unwrap();
        assert_eq!(b.first(), ea - ea % 16);
        assert_eq!(b.last(), ea - ea % 16 + 15);
    } else if u64::from(ea) + 16 > 1 << 32 {
        assert_eq!(actual, Err(Error::Overflow));
    } else {
        assert_eq!(
            actual,
            Err(Error::Misaligned {
                address: ea,
                alignment: 16
            })
        );
    }
}

#[kani::proof]
fn word_value_and_doubleword_addition() {
    let lo: u32 = kani::any();
    let hi: Option<u32> = kani::any();
    let imm: i16 = kani::any();
    let (word, upper): (bool, bool) = kani::any();
    let dst = |byte_offset, byte_len| {
        L::General(GeneralStorage {
            register: R::T0,
            byte_offset,
            byte_len,
        })
    };
    let ins = Instruction::new(
        if word { F::Addiu } else { F::Daddiu },
        Operands::SignedImmediate {
            destination: R::T0,
            source: R::A0,
            immediate: imm,
        },
    )
    .unwrap();
    let actual = R5900::overlapping_constant(
        &ins,
        &AnalysisPoint::new(0),
        &dst(if upper { 4 } else { 0 }, 4),
        &dst(0, 8),
        |l| match l {
            L::General(GeneralStorage {
                register: R::A0,
                byte_offset: 0,
                byte_len: 4,
            }) => Some(lo),
            L::General(GeneralStorage {
                register: R::A0,
                byte_offset: 4,
                byte_len: 4,
            }) => hi,
            _ => None,
        },
    );
    let total = i64::from(lo) + i64::from(imm);
    let expected = if word {
        // Source interpreted as a signed 64-bit integer must fit i32.
        hi.filter(|&h| i32::try_from((i64::from(h) << 32) | i64::from(lo)).is_ok())
            .map(|_| {
                if upper {
                    if (total as i32) < 0 { u32::MAX } else { 0 }
                } else {
                    total as u32
                }
            })
    } else if upper {
        hi.map(|h| (i64::from(h) + total.div_euclid(1 << 32)) as u32)
    } else {
        Some(total as u32)
    };
    assert_eq!(actual, expected);
}
