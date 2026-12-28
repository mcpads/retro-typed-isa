//! Native Group 3 (table C-4), including the V30MZ exclusion.
//! Bit addresses in §1.3.9 wrap. Length selectors in EXT/INS must
//! instead be in 0..=15 (pp. 82, 93).
use super::*;
use v30::{BitFieldLength, BitIndex};

pub(super) fn verify() {
    for op in 0..=255 {
        for prefix in segments() {
            let mut head = start(prefix, 0x0f);
            head.push(op);
            match op {
                0x10..=0x1f | 0x28 | 0x2a | 0x31 | 0x33 | 0x39 | 0x3b => {
                    for mr in 0u8..=255 {
                        let mut bytes = head.clone();
                        bytes.push(mr);
                        if matches!(op, 0x31 | 0x33 | 0x39 | 0x3b) {
                            field(prefix, bytes, op, mr);
                        } else {
                            bit(prefix, bytes, op, mr);
                        }
                    }
                }
                0x20 | 0x22 | 0x26 => {
                    let i = match op {
                        0x20 => I::Add4s,
                        0x22 => I::Sub4s,
                        _ => I::Cmp4s,
                    };
                    verify_pair(&head, &head, source(prefix, i), true);
                }
                0xff if prefix.is_none() => {
                    for vector in 0..=255 {
                        let raw = [0x0f, op, vector];
                        verify_pair(&raw, &raw, I::Brkem { vector }, true);
                    }
                }
                _ => invalid(&head),
            }
        }
    }
}

fn source(prefix: Prefix, i: I) -> I {
    match prefix {
        Some((_, segment)) => I::SegmentOverride {
            segment,
            instruction: Box::new(i),
        },
        None => i,
    }
}

fn field(prefix: Prefix, mut bytes: Vec<u8>, op: u8, mr: u8) {
    let ext = op & 2 != 0;
    let imm = op & 8 != 0;
    if mr < 0xc0 || (imm && mr & 0x38 != 0) || (prefix.is_some() && !ext) {
        return invalid(&bytes);
    }
    let bit_offset = BYTE[(mr & 7) as usize];
    if imm {
        for b in 0u8..=255 {
            bytes.push(b);
            if b >= 16 {
                invalid(&bytes);
            } else {
                let length = BitFieldLength::try_from(b).unwrap();
                assert_eq!(length.bit_count(), b + 1);
                let i = if ext {
                    I::ExtImm { bit_offset, length }
                } else {
                    I::InsImm { bit_offset, length }
                };
                verify_pair(&bytes, &bytes, source(prefix, i), true);
            }
            bytes.pop();
        }
    } else {
        let length = BYTE[((mr >> 3) & 7) as usize];
        let i = if ext {
            I::Ext { bit_offset, length }
        } else {
            I::Ins { bit_offset, length }
        };
        verify_pair(&bytes, &bytes, source(prefix, i), true);
    }
}

fn bit(prefix: Prefix, mut bytes: Vec<u8>, op: u8, mr: u8) {
    if mr & 0x38 != 0 || (mr >= 0xc0 && prefix.is_some()) {
        return invalid(&bytes);
    }
    let target = rm(&mut bytes, prefix, mr, width(op));
    if op == 0x28 || op == 0x2a {
        let i = if op == 0x28 {
            I::Rol4 { rm: target }
        } else {
            I::Ror4 { rm: target }
        };
        return verify_pair(&bytes, &bytes, i, true);
    }
    let kind = |target, bit| match (op >> 1) & 3 {
        0 => I::Test1 { target, bit },
        1 => I::Clr1 { target, bit },
        2 => I::Set1 { target, bit },
        _ => I::Not1 { target, bit },
    };
    if op < 0x18 {
        verify_pair(&bytes, &bytes, kind(target, BitIndex::Cl), true);
    } else {
        let bits = if op & 1 == 0 { 8 } else { 16 };
        let mut canonical = bytes.clone();
        for raw in 0..=255 {
            bytes.push(raw);
            canonical.push(raw % bits);
            let i = kind(target.clone(), BitIndex::Immediate(raw % bits));
            verify_pair(&bytes, &canonical, i, true);
            bytes.pop();
            canonical.pop();
        }
    }
}
