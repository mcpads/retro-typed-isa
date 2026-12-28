//! NEC V Series, ch. 2 and Appendix C, tables 1, 2, 4. V30MZ
//! A13761EJ1V0UM00 Appendix A excludes 0F, REPC/REPNC and FPO2.
//! Compare the source, effective operands and preferred bytes separately.
use super::{
    nec_address::{BASES, BYTE, SEGMENTS, WORD, reg},
    pair::{check, reject},
};
use typed_isa_core::TypedIsa;
use v30::{
    CodeLocation, EffectiveAddress as Ea, EffectiveAddressBase as Base,
    EffectiveAddressDisplacement::{Absolute, Signed},
    Instruction as I,
    Operand::{self, *},
    OperandSize::{self, Byte, Word},
    SegmentRegister as S, V30,
};
use v30mz::V30Mz;

#[path = "nec_map/modrm.rs"]
mod modrm;
#[path = "nec_map/primary.rs"]
mod primary;
#[path = "nec_map/secondary.rs"]
mod secondary;
const PC: CodeLocation = CodeLocation {
    seg: 0x1234,
    off: 0xfffe,
};
type Prefix = Option<(u8, S)>;

fn segments() -> impl Iterator<Item = Prefix> {
    [None].into_iter().chain(SEGMENTS.map(Some))
}

fn start(prefix: Prefix, code: u8) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8);
    if let Some((b, _)) = prefix {
        bytes.push(b);
    }
    bytes.push(code);
    bytes
}

fn padded(bytes: &[u8]) -> [u8; 16] {
    let mut input = [0; 16];
    input[..bytes.len()].copy_from_slice(bytes);
    input
}

#[track_caller]
fn invalid(bytes: &[u8]) {
    let input = padded(bytes);
    reject::<V30>(PC, &input);
    reject::<V30Mz>(PC, &input);
}

#[track_caller]
fn alias<P: TypedIsa<CodeLocation = CodeLocation>>(raw: &[u8], i: &P::Instruction) {
    let result = P::decode_one(&padded(raw), &PC);
    assert!(
        result
            .as_ref()
            .is_ok_and(|d| d.source().as_slice() == raw && d.instruction() == i),
        "{} at {raw:02x?}, expected {i:?}, got {result:?}",
        P::PROFILE_ID
    );
}

#[track_caller]
fn verify_pair(raw: &[u8], canonical: &[u8], expected: I, native_only: bool) {
    if raw != canonical {
        alias::<V30>(raw, &expected);
    }
    let mz = v30mz::Instruction::new(expected.clone());
    check::<V30>(PC, canonical, expected);
    if native_only {
        assert!(mz.is_err(), "V30MZ accepted {canonical:02x?}");
        reject::<V30Mz>(PC, &padded(raw));
    } else {
        let i = mz.unwrap();
        if raw != canonical {
            alias::<V30Mz>(raw, &i);
        }
        check::<V30Mz>(PC, canonical, i);
    }
}

fn alu(n: u8, dest: Operand, src: Operand) -> I {
    match n {
        0 => I::Add { dest, src },
        1 => I::Or { dest, src },
        2 => I::Adc { dest, src },
        3 => I::Sbb { dest, src },
        4 => I::And { dest, src },
        5 => I::Sub { dest, src },
        6 => I::Xor { dest, src },
        7 => I::Cmp { a: dest, b: src },
        _ => unreachable!(),
    }
}

fn width(op: u8) -> OperandSize {
    if op & 1 == 0 { Byte } else { Word }
}
fn immediate(size: OperandSize, v: u16) -> Operand {
    if size == Byte {
        Imm8(v as u8)
    } else {
        Imm16(v)
    }
}

// Fixed, non-shortenable representatives. ADD varies all displacements
// independently in nec_address.rs.
fn rm(bytes: &mut Vec<u8>, prefix: Prefix, mr: u8, size: OperandSize) -> Operand {
    let n = mr & 7;
    let base = BASES[n as usize];
    let (base, disp) = match (mr >> 6, n) {
        (0, 6) => {
            bytes.extend([0x13, 0x89]);
            (Base::Direct, Absolute(0x8913))
        }
        (0, _) => (base, Signed(0)),
        (1, _) => {
            bytes.push(0xd5);
            (base, Signed(-43))
        }
        (2, _) => {
            bytes.extend([0x12, 0x98]);
            (base, Signed(0x9812u16 as i16))
        }
        _ => return reg(u8::from(size == Word), n),
    };
    Mem(Ea::new(prefix.map(|p| p.1), base, disp, size).unwrap())
}

fn values(full: bool, bytes: u8, mut run: impl FnMut(u16)) {
    match bytes {
        0 => run(0),
        1 => (0..=255).for_each(run),
        2 if full => (0..=u16::MAX).for_each(run),
        2 => [
            0, 1, 0x7f, 0x80, 0x7fff, 0x8000, 0x8319, 0xff7f, 0xff80, 0xffff,
        ]
        .into_iter()
        .for_each(run),
        _ => unreachable!(),
    }
}

pub(crate) fn verify(full: bool) {
    for code in 0..=255 {
        match code {
            0x0f => secondary::verify(),
            // All nine prefixes are crossed with every string in nec_prefix.
            0x26 | 0x2e | 0x36 | 0x3e | 0x64 | 0x65 | 0xf0 | 0xf2 | 0xf3 => (),
            0x63 | 0xd6 | 0xf1 => invalid(&[code]),
            0x00..=0x3f if code & 7 < 4 => modrm::verify(code, full),
            0x62
            | 0x66
            | 0x67
            | 0x69
            | 0x6b
            | 0x80..=0x8f
            | 0xc0
            | 0xc1
            | 0xc4..=0xc7
            | 0xd0..=0xd3
            | 0xd8..=0xdf
            | 0xf6
            | 0xf7
            | 0xfe
            | 0xff => modrm::verify(code, full),
            _ => primary::verify(code, full),
        }
    }
}
