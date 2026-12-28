//! NEC U10082EJ1V0UM00 §5.1, Tables 5-1..5-9 and Appendix C.
//! Bytes are two successive little-endian halfwords, even where the
//! high part of a displacement occupies the first halfword.
use super::check;
use typed_isa_core::TypedIsa;
use v810::{
    FloatingOperation as F, Instruction as I, LogicalImmediateOperation as L, MemoryOperation as M,
    Register, V810,
};

fn long(first: u16, second: u16) -> Option<I> {
    let source = Register::new((first % 32) as u8).unwrap();
    let destination = Register::new(((first / 32) % 32) as u8).unwrap();
    Some(match first >> 10 {
        0x28 => I::MoveAddress {
            source,
            destination,
            immediate: second as i16,
        },
        0x29 => I::AddImmediate {
            source,
            destination,
            immediate: second as i16,
        },
        op @ (0x2a | 0x2b) => {
            if second % 2 != 0 {
                return None;
            }
            let page = i32::from(first % 1024);
            let signed = if page >= 512 { page - 1024 } else { page };
            let d = signed * 65536 + i32::from(second);
            if op == 0x2a {
                I::JumpRelative(d)
            } else {
                I::JumpAndLink(d)
            }
        }
        op @ 0x2c..=0x2f => I::LogicalImmediate {
            operation: [L::Or, L::And, L::Xor, L::MoveHigh][usize::from(op - 0x2c)],
            source,
            destination,
            immediate: second,
        },
        0x3e => I::Floating {
            // The low ten bits of the second halfword are RFU.
            operation: match second {
                0x0000 => F::Compare,
                0x0800 => F::ConvertWordToFloat,
                0x0c00 => F::ConvertFloatToWord,
                0x1000 => F::Add,
                0x1400 => F::Subtract,
                0x1800 => F::Multiply,
                0x1c00 => F::Divide,
                0x2c00 => F::TruncateFloatToWord,
                _ => return None,
            },
            source,
            destination,
        },
        op => I::Memory {
            operation: match op {
                0x30 => M::LoadByte,
                0x31 => M::LoadHalfword,
                0x33 => M::LoadWord,
                0x34 => M::StoreByte,
                0x35 => M::StoreHalfword,
                0x37 => M::StoreWord,
                0x38 => M::InputByte,
                0x39 => M::InputHalfword,
                0x3a => M::CompareExchange,
                0x3b => M::InputWord,
                0x3c => M::OutputByte,
                0x3d => M::OutputHalfword,
                0x3f => M::OutputWord,
                0x32 | 0x36 => return None,
                _ => unreachable!(),
            },
            base: source,
            register: destination,
            displacement: second as i16,
        },
    })
}

pub(crate) fn verify(first: u16, second: u16) -> bool {
    let [a, b] = first.to_le_bytes();
    let [c, d] = second.to_le_bytes();
    let raw = [a, b, c, d];
    if let Some(i) = long(first, second) {
        check::<V810>(0x1000, &raw, i);
        true
    } else {
        assert!(
            V810::decode_one(&raw, &0x1000).is_err(),
            "{first:04x} {second:04x}"
        );
        false
    }
}
