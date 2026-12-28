//! ARM DDI 0100I, A7.1.17. The signed upper half is scaled by
//! 4096 bytes. The low half contributes halfwords, with bit 0 of a
//! BLX suffix required to be zero. Both Thumb placements are legal.
use super::{check, reject, unencodable};
use arm7tdmi::{Arm7TdmiThumb as V4, ThumbInstruction as T};
use arm946e_s::{Arm946EsThumb as V5, ThumbInstruction as U};

const PC: u32 = 0x0400_0000;

#[test]
fn thumb_long_branch_fields() {
    for signed in -1024i32..1024 {
        let hi = (0xf000 | signed as u16 & 0x7ff).to_le_bytes();
        for suffix in 0..2048u16 {
            let displacement = signed * 4096 + i32::from(suffix) * 2;
            let [a, b] = suffix.to_le_bytes();
            let bl = [hi[0], hi[1], a, 0xf8 | b];
            let blx = [hi[0], hi[1], a, 0xe8 | b];
            let op = T::BranchLink { displacement };
            let exchange = U::BranchLinkExchangeImmediate { displacement };
            for pc in [PC, PC + 2] {
                check::<V4>(pc, &bl, op);
                check::<V5>(pc, &bl, U::Armv4T(op));
                reject::<V4>(pc, &blx);
                if suffix & 1 == 0 {
                    check::<V5>(pc, &blx, exchange);
                } else {
                    reject::<V5>(pc, &blx);
                    unencodable::<V5>(pc, exchange);
                }
            }
        }
    }
}

#[test]
fn thumb_incomplete_and_non_branch_suffixes() {
    for upper in 0xf000u16..=0xf7ff {
        let [a, b] = upper.to_le_bytes();
        for last in 0..=255 {
            let raw = [a, b, last];
            reject::<V4>(PC, &raw);
            reject::<V5>(PC, &raw);
        }
    }
    // Sweep all other low-halfword selectors at both displacement signs.
    for upper in [0xf3ffu16, 0xf400] {
        let [a, b] = upper.to_le_bytes();
        for lower in (0u16..0xe800).chain(0xf000..0xf800) {
            let [c, d] = lower.to_le_bytes();
            reject::<V4>(PC, &[a, b, c, d]);
            reject::<V5>(PC, &[a, b, c, d]);
        }
    }
}
