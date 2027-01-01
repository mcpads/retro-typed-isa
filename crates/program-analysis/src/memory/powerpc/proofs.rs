//! Compare the address and transfer helpers against the IBM manual's
//! bit numbering and against mathematical (wide) endpoint arithmetic.
use super::*;
use ::powerpc_gekko_750cl::{GeneralRegister, MemoryAddress, QuantizationRegister};

#[kani::proof]
fn zero_base_and_real_r0_index() {
    let x: u32 = kani::any();
    let y: u32 = kani::any();
    let d: i16 = kani::any();
    let no_base: bool = kani::any();
    let r0 = GeneralRegister::new(0).unwrap();
    let r1 = GeneralRegister::new(1).unwrap();
    let base = if no_base { None } else { Some(r1) };
    let read = |l: &L| {
        match *l {
            L::GeneralRegister(r) if r == r0 => Some(x),
            L::GeneralRegister(r) if r == r1 => Some(y),
            _ => None,
        }
        .into()
    };
    let b = if no_base { 0 } else { i64::from(y) };
    let offset = effective(MemoryAddress::BaseOffset { base, offset: d }, read);
    let indexed = effective(MemoryAddress::BaseIndex { base, index: r0 }, read);
    assert_eq!(offset.constant(), Some((b + i64::from(d)) as u32));
    assert_eq!(indexed.constant(), Some((b + i64::from(x)) as u32));
    // Gekko §3.5.1. Any request can have two incoming cache states
    // which agree on the GPRs but contain different dirty tags.
    let displaced = effective(MemoryAddress::EvictedCacheBlock { base, index: r0 }, read);
    assert_eq!(displaced.constant(), None);
}

#[kani::proof]
fn gqr_selects_element_width_and_alignment() {
    let raw: u32 = kani::any();
    let index: u8 = kani::any();
    let load: bool = kani::any();
    let w: bool = kani::any();
    let q = QuantizationRegister::new(index % 8).unwrap();
    let source = if load {
        QuantizationSource::Load(q)
    } else {
        QuantizationSource::Store(q)
    };
    let width = if w {
        PairedSingleWidth::Single
    } else {
        PairedSingleWidth::Pair
    };
    let actual = quantized(source, width, |l| {
        (*l == L::QuantizationRegister(q)).then_some(raw)
    });
    // Tables 2-19, 2-20. Select the final three bits in the
    // corresponding half of the big-endian register diagram.
    let bytes = raw.to_be_bytes();
    let kind = bytes[if load { 1 } else { 3 }] % 8;
    let expected = match kind {
        0 => Ok((if w { 4 } else { 8 }, 4)),
        1..=3 => Err(Error::Unsupported),
        _ => Ok(((1 + u32::from(kind % 2)) * (2 - u32::from(w)), 1)),
    };
    assert_eq!(actual, expected);
    assert_eq!(quantized(source, width, |_| None), Err(Error::Unresolved));
}

#[kani::proof]
fn string_page_and_segment_limits() {
    let start: u32 = kani::any();
    let n: u8 = kani::any();
    kani::assume((1..=127).contains(&n));
    let first = u64::from(start);
    let last = first + u64::from(n) - 1;
    let boundary = if first % 4 == 0 {
        256 * 1024 * 1024
    } else {
        4096
    };
    let actual = string(start, n.into());
    assert_eq!(actual.is_ok(), first / boundary == last / boundary);
    if let Ok(b) = actual {
        assert_eq!(u64::from(b.first()), first);
        assert_eq!(u64::from(b.last()), last);
    }
}
