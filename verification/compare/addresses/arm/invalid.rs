//! Out-of-domain requests that cannot be generated from a valid field.
use super::{
    A, Condition, DecodeError, EncodeError, T, decode_thumb_bytes, encode_arm_bytes,
    encode_thumb_bytes,
};

pub(super) fn compare() {
    // Offsets in bytes. Reject a lost low bit or either out-of-range step.
    for (limit, step, encode) in [
        (1 << 25, 4, arm as fn(i32) -> EncodeError),
        (1 << 22, 2, link),
        (1 << 11, 2, unconditional),
        (1 << 8, 2, conditional),
    ] {
        for offset in [-limit - step, limit] {
            assert!(matches!(
                encode(offset),
                EncodeError::FieldOutOfRange { .. }
            ));
        }
        for offset in 1..step {
            for value in [-offset, offset] {
                assert!(matches!(encode(value), EncodeError::UnalignedField { .. }));
            }
        }
    }

    // ARMv4T Thumb BL requires both halfwords and a 11111 suffix.
    for first in [0xf000_u16, 0xf7ff] {
        let [a, b] = first.to_le_bytes();
        for len in [2, 3] {
            assert_eq!(
                decode_thumb_bytes(&[a, b, 0][..len]),
                Err(DecodeError::UnexpectedEnd {
                    needed: 4,
                    got: len
                })
            );
        }
        for tag in 0..31_u16 {
            let [c, d] = (tag << 11).to_le_bytes();
            assert_eq!(
                decode_thumb_bytes(&[a, b, c, d]),
                Err(DecodeError::ReservedEncoding {
                    width: 16,
                    value: u32::from(first)
                })
            );
        }
    }
}

fn arm(displacement: i32) -> EncodeError {
    encode_arm_bytes(&A::Branch {
        condition: Condition::Always,
        link: false,
        displacement,
    })
    .unwrap_err()
}

fn link(displacement: i32) -> EncodeError {
    encode_thumb_bytes(&T::BranchLink { displacement }).unwrap_err()
}

fn unconditional(value: i32) -> EncodeError {
    encode_thumb_bytes(&T::UnconditionalBranch {
        displacement: value.try_into().unwrap(),
    })
    .unwrap_err()
}

fn conditional(value: i32) -> EncodeError {
    encode_thumb_bytes(&T::ConditionalBranch {
        condition: Condition::NotEqual,
        displacement: value.try_into().unwrap(),
    })
    .unwrap_err()
}
