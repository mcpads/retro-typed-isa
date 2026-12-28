//! Native V30 and V30MZ ADD, mod, reg and r/m fields (NEC ch. 2).
//! Predict both the exact bytes consumed and the preferred displacement.
use super::check;
use typed_isa_core::TypedIsa;
use v30::{
    CodeLocation, EffectiveAddress as Ea, EffectiveAddressBase as Base,
    EffectiveAddressDisplacement::{Absolute, Signed},
    Instruction as I,
    Operand::{self, *},
    OperandSize::{Byte, Word},
    Register8 as B, Register16 as W, SegmentRegister as S, V30,
};
use v30mz::V30Mz;
const PC: CodeLocation = CodeLocation {
    seg: 0,
    off: 0x1000,
};

pub(crate) const SEGMENTS: [(u8, S); 4] =
    [(0x26, S::ES), (0x2e, S::CS), (0x36, S::SS), (0x3e, S::DS)];
pub(crate) const BASES: [Base; 8] = [
    Base::BxSi,
    Base::BxDi,
    Base::BpSi,
    Base::BpDi,
    Base::Si,
    Base::Di,
    Base::Bp,
    Base::Bx,
];

pub(crate) const BYTE: [B; 8] = [B::AL, B::CL, B::DL, B::BL, B::AH, B::CH, B::DH, B::BH];
pub(crate) const WORD: [W; 8] = [W::AX, W::CX, W::DX, W::BX, W::SP, W::BP, W::SI, W::DI];

pub(crate) fn reg(code: u8, n: u8) -> Operand {
    if code & 1 == 0 {
        Reg8(BYTE[n as usize])
    } else {
        Reg16(WORD[n as usize])
    }
}

fn add(prefix: Option<(u8, S)>, code: u8, mr: u8, d: i16) {
    let mode = mr >> 6;
    let r = (mr >> 3) & 7;
    let rm = mr & 7;
    let mut bytes = Vec::with_capacity(5);
    if let Some((byte, _)) = prefix {
        bytes.push(byte);
    }
    let pos = bytes.len();
    bytes.extend([code, mr]);
    let mut canonical = bytes.clone();
    let size = if code & 1 == 0 { Byte } else { Word };
    let field = reg(code, r);
    let other = match (mode, rm) {
        (3, _) => {
            if code >= 2 {
                canonical[pos] -= 2;
                canonical[pos + 1] = 0xc0 | rm << 3 | r;
            }
            reg(code, rm)
        }
        (0, 6) => {
            bytes.extend(d.to_le_bytes());
            canonical.extend(d.to_le_bytes());
            Mem(Ea::new(prefix.map(|p| p.1), Base::Direct, Absolute(d as u16), size).unwrap())
        }
        _ => {
            match mode {
                0 => assert_eq!(d, 0),
                1 => bytes.push(d as u8),
                _ => bytes.extend(d.to_le_bytes()),
            }
            canonical[pos + 1] &= 0x3f;
            if d != 0 || rm == 6 {
                if let Ok(byte) = i8::try_from(d) {
                    canonical[pos + 1] |= 0x40;
                    canonical.push(byte as u8);
                } else {
                    canonical[pos + 1] |= 0x80;
                    canonical.extend(d.to_le_bytes());
                }
            }
            Mem(Ea::new(prefix.map(|p| p.1), BASES[rm as usize], Signed(d), size).unwrap())
        }
    };
    let (dest, src) = if code < 2 {
        (other, field)
    } else {
        (field, other)
    };
    let expected = I::Add { dest, src };
    let mz = v30mz::Instruction::new(expected.clone()).unwrap();
    if bytes != canonical {
        let a = V30::decode_one(&bytes, &PC).unwrap();
        let b = V30Mz::decode_one(&bytes, &PC).unwrap();
        assert_eq!(a.source().as_slice(), bytes);
        assert_eq!(b.source().as_slice(), bytes);
        assert_eq!(a.instruction(), &expected);
        assert_eq!(b.instruction(), &mz);
    }
    check::<V30>(PC, &canonical, expected);
    check::<V30Mz>(PC, &canonical, mz);
}

pub(crate) fn addresses(full: bool) {
    for prefix in [None].into_iter().chain(SEGMENTS.map(Some)) {
        for code in 0..4 {
            for mr in 0u8..=255 {
                match (mr >> 6, mr & 7) {
                    (0, 6) | (2, _) => {
                        if full {
                            for d in i16::MIN..=i16::MAX {
                                add(prefix, code, mr, d);
                            }
                        } else {
                            for d in [i16::MIN, -129, -128, -1, 0, 1, 127, 128, i16::MAX] {
                                add(prefix, code, mr, d);
                            }
                        }
                    }
                    _ if full => (),
                    (1, _) => {
                        for d in -128..=127 {
                            add(prefix, code, mr, d);
                        }
                    }
                    (3, _) if prefix.is_some() => (),
                    _ => add(prefix, code, mr, 0),
                }
            }
        }
    }
}
