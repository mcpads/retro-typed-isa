//! U10504EJ7V0UM00 pp. 128, 373, 411, 441–448. Check the two address
//! intervals separately and compute displacements in a wider integer.
use super::*;
use crate::RegisterProfile;
use ::vr4300::{AnalysisPoint, ImmediateArithmeticOperation, MemoryAddress};
use typed_isa_core::ByteSelection;

#[kani::proof]
fn canonical_image_range() {
    let address: u64 = kani::any();
    let width: u32 = kani::any();
    let end = u128::from(address) + u128::from(width);
    let lower = end <= 1 << 31;
    let upper = address >= 0xffff_ffff_8000_0000 && end <= 1 << 64;
    let actual = address.instruction_bytes(width);
    if width != 0 && (lower || upper) {
        let bytes = actual.unwrap();
        assert_eq!(bytes.first(), address as u32);
        assert_eq!(bytes.last(), (end - 1) as u32);
    } else {
        assert!(actual.is_none());
    }
}

fn signed(n: u32) -> i64 {
    i64::from(n) - (i64::from(n >> 31) << 32)
}

#[kani::proof]
fn word_and_doubleword_adds() {
    let input: u32 = kani::any();
    let immediate: i16 = kani::any();
    let sum = signed(input) + i64::from(immediate);
    let read = |l: &L| (*l == L::GeneralRegister(R::A0)).then_some(input);
    let add = |operation| {
        let ins = I::ImmediateArithmetic {
            operation,
            source: R::A0,
            destination: R::A0,
            immediate,
        };
        Vr4300Fr0::constant(
            &ins,
            &AnalysisPoint::new(0),
            &L::GeneralRegister(R::A0),
            read,
        )
    };
    let word = (sum & 0xffff_ffff) as u32;
    assert_eq!(add(ImmediateArithmeticOperation::AddUnsigned), Some(word));
    assert_eq!(
        add(ImmediateArithmeticOperation::DoublewordAddUnsigned),
        (signed(word) == sum).then_some(word)
    );
}

#[kani::proof]
fn effective_bytes() {
    let zero: bool = kani::any();
    let known: bool = kani::any();
    let input: u32 = kani::any();
    let offset: i16 = kani::any();
    let merge: bool = kani::any();
    let left: bool = kani::any();
    let size = kani::any::<u8>() & 3;
    let width = 1u8 << if merge { size | 2 } else { size };
    let m = MemoryLocation {
        address: MemoryAddress {
            base: if zero { R::ZERO } else { R::A0 },
            offset,
        },
        width: if merge {
            MemoryWidth::Merge(width)
        } else {
            MemoryWidth::Known(width)
        },
        selection: if !merge {
            ByteSelection::Contiguous
        } else if left {
            ByteSelection::From { element_bytes: 1 }
        } else {
            ByteSelection::Through { element_bytes: 1 }
        },
    };
    let actual = operand(m, |l| {
        (known && *l == L::GeneralRegister(R::A0)).then_some(input)
    });
    if !zero && !known {
        assert_eq!(actual, Err(Error::Unresolved));
        return;
    }
    let address = (if zero { 0 } else { signed(input) }) + i64::from(offset);
    let mask = i64::from(width) - 1;
    let first = if merge && !left {
        address & !mask
    } else {
        address
    };
    let last = if !merge {
        address + mask
    } else if left {
        address | mask
    } else {
        address
    };
    if first < -(1 << 31) || last >= 1 << 31 || (first < 0 && last >= 0) {
        assert_eq!(actual, Err(Error::Overflow));
    } else if !merge && address & mask != 0 {
        assert_eq!(
            actual,
            Err(Error::Misaligned {
                address: address as u32,
                alignment: width.into()
            })
        );
    } else {
        let bytes = actual.unwrap();
        assert_eq!(bytes.first(), first as u32);
        assert_eq!(bytes.last(), last as u32);
    }
}
