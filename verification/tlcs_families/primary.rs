//! CPU900H-42, -78, -95, -98, -158, -164, -166 and -168.
//! The single-selector rows with no operands are in identity/tlcs.rs.
use super::*;
use tlcs900h::{
    CurrentRegister,
    MainInstruction::{self, *},
};

fn primary(bytes: &[u8], m: MainInstruction) {
    check::<Tlcs900H>(0x94_2713, bytes, I::Main(m));
}

fn imm32(r: CurrentRegister, code: u8, v: u32) {
    let [a, b, c, d] = v.to_le_bytes();
    primary(
        &[0x40 + code, a, b, c, d],
        LoadCurrentImmediate {
            destination: r,
            size: Long,
            value: v,
        },
    );
}

pub(crate) fn primary_fields(full: bool) {
    for op in [1, 4, 0x1f].into_iter().chain(0x50..=0x57) {
        for second in 0..=255 {
            reject::<Tlcs900H>(0, &[op, second, 0, 0, 0, 0, 0, 0, 0, 0]);
        }
    }
    for n in 0..=u8::MAX {
        match n {
            0..=6 => primary(&[6, n], EnableInterrupt(n)),
            7 => primary(&[6, n], DisableInterrupt),
            _ => reject::<Tlcs900H>(0, &[6, n, 0, 0, 0, 0, 0, 0, 0, 0]),
        }
        if n >= 7 {
            assert!(Tlcs900H::form(&I::Main(EnableInterrupt(n))).is_err());
            assert!(Tlcs900H::encode_one(&I::Main(EnableInterrupt(n)), &0).is_err());
        }
        if n >= 8 {
            assert!(Tlcs900H::form(&I::Main(SoftwareInterrupt(n))).is_err());
            assert!(Tlcs900H::encode_one(&I::Main(SoftwareInterrupt(n)), &0).is_err());
        }
        primary(&[9, n], PushImmediateByte(n));
        for (code, condition) in (0..).zip(CC) {
            primary(
                &[0x60 + code, n],
                JumpRelative {
                    condition,
                    displacement: n as i8,
                },
            );
        }
        for code in 0..8 {
            primary(
                &[0x20 + code, n],
                LoadCurrentImmediate {
                    destination: reg(code),
                    size: Byte,
                    value: u32::from(n),
                },
            );
        }
        for a in 0..=255 {
            primary(
                &[8, a, n],
                LoadDirect8Byte {
                    address: a,
                    value: n,
                },
            );
            primary(
                &[0xf7, 0x13, a, 0xad, n, 0x78],
                LoadExtract {
                    address: a,
                    value: n,
                    filler: [0x13, 0xad, 0x78],
                },
            );
        }
    }
    for word in 0..=u16::MAX {
        let [l, h] = word.to_le_bytes();
        for (op, m) in [
            (0x0b, PushImmediateWord(word)),
            (0x0f, ReturnAndDeallocate(word)),
            (0x1a, JumpDirect16(word)),
            (0x1c, CallDirect16(word)),
            (0x1e, CallRelative(word as i16)),
        ] {
            primary(&[op, l, h], m);
        }
        for (code, condition) in (0..).zip(CC) {
            primary(
                &[0x70 + code, l, h],
                JumpRelativeLong {
                    condition,
                    displacement: word as i16,
                },
            );
        }
        for code in 0..8 {
            primary(
                &[0x30 + code, l, h],
                LoadCurrentImmediate {
                    destination: reg(code),
                    size: Word,
                    value: u32::from(word),
                },
            );
        }
        let upper = |a: u8| {
            primary(
                &[0x0a, a, l, h],
                LoadDirect8Word {
                    address: a,
                    value: word,
                },
            );
            let dest = u32::from(word) + (u32::from(a) << 16);
            primary(&[0x1b, l, h, a], JumpDirect24(dest));
            primary(&[0x1d, l, h, a], CallDirect24(dest));
        };
        if full {
            (0..=255).for_each(upper);
        } else {
            [0, 0x7f, 0x80, 255].into_iter().for_each(upper);
        }
    }
    for code in 0..8 {
        let r = reg(code);
        for v in [0, u32::MAX, 0xc9e4_8d1a] {
            imm32(r, code, v);
        }
        for b in 0..32 {
            imm32(r, code, 1 << b);
            imm32(r, code, !(1 << b));
        }
    }
}
