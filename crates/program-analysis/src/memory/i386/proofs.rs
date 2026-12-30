use super::{Error, Segment};
use crate::profiles::i386::effective;
use ::i386::{
    Address16Base, Displacement, EffectiveAddress, GeneralRegister::Doubleword,
    Location::GeneralRegister, Register32 as R, Scale, ScaledIndex,
};

// Independent half-open arithmetic over mathematical offsets and linear
// bytes. All sums fit in u64, including a limit of 0xffff_ffff.
#[kani::proof]
fn segment_bytes() {
    let base: u32 = kani::any();
    let limit: u32 = kani::any();
    let offset: u32 = kani::any();
    let width: u32 = kani::any();
    let probe: u32 = kani::any();
    let result = Segment { base, limit }.bytes(offset, width);
    let start = u64::from(base) + u64::from(offset);
    let end = start + u64::from(width);
    if width == 0 {
        assert_eq!(result, Err(Error::InvalidLayout));
    } else if end > u64::from(base) + u64::from(limit) + 1 || end > 1 << 32 {
        assert_eq!(result, Err(Error::Overflow));
    } else {
        let span = result.unwrap();
        assert_eq!(
            span.first() <= probe && probe <= span.last(),
            start <= u64::from(probe) && u64::from(probe) < end
        );
    }
}

// A 16-bit address selects BP and SI even if only EBP and ESI are bound.
#[kani::proof]
#[kani::unwind(4)]
fn bp_si_offset() {
    let bp: u32 = kani::any();
    let si: u32 = kani::any();
    let d: i16 = kani::any();
    let address = EffectiveAddress::bits16(Address16Base::BpSi, Displacement::Word(d)).unwrap();
    let result = effective(address, |l| match l {
        GeneralRegister(Doubleword(R::Ebp)) => Some(bp),
        GeneralRegister(Doubleword(R::Esi)) => Some(si),
        _ => None,
    });
    let sum = i64::from(bp) + i64::from(si) + i64::from(d);
    assert_eq!(result, Some(sum.rem_euclid(65536) as u32));
}

// Every SIB scale with arbitrary EBP, ECX and signed displacement. Form
// the sum without intermediate wrap, then project its low 32 bits.
#[kani::proof]
fn sib_offset() {
    let bp: u32 = kani::any();
    let cx: u32 = kani::any();
    let shift = kani::any::<u8>() & 3;
    let d: i32 = kani::any();
    let index = ScaledIndex::new(R::Ecx, Scale::from_field(shift).unwrap()).unwrap();
    let address =
        EffectiveAddress::bits32(Some(R::Ebp), Some(index), Displacement::Doubleword(d), true)
            .unwrap();
    let result = effective(address, |l| match l {
        GeneralRegister(Doubleword(R::Ebp)) => Some(bp),
        GeneralRegister(Doubleword(R::Ecx)) => Some(cx),
        _ => None,
    });
    let sum = i64::from(bp) + (i64::from(cx) << shift) + i64::from(d);
    assert_eq!(result, Some(sum as u32));
}
