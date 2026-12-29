//! Nintendo Game Boy Programming Manual, CPU tables and Pan Docs
//! https://gbdev.io/pandocs/CPU_Instruction_Set.html
//! Zilog UM008011-0816 pp. 67–291. The identity tests cover the
//! unprefixed and prefixed selectors. Cross each immediate field here.
use super::{check, reject};

#[test]
fn sm83_all_literals_and_offsets() {
    use sm83::{
        AluOperation::*,
        ByteOperand::*,
        Condition::{Nc, Nz, Z},
        Instruction::*,
        Register16 as R, Sm83,
    };
    let emit = |bytes: &[u8], i| check::<Sm83>(0x4000, bytes, i);
    for value in 0..=u8::MAX {
        let disp = value as i8;
        for (n, r) in (0..).zip([B, C, D, E, H, L, IndirectHl, A]) {
            emit(&[6 | n << 3, value], Load8Immediate(r, value));
        }
        for (n, op) in (0..).zip([Add, Adc, Sub, Sbc, And, Xor, Or, Cp]) {
            emit(&[0xc6 | n << 3, value], AluImmediate(op, value));
        }
        for (n, c) in (0..).zip([Nz, Z, Nc, sm83::Condition::C]) {
            emit(&[0x20 | n << 3, value], JumpRelativeIf(c, disp));
        }
        for (code, i) in [
            (0x18, JumpRelative(disp)),
            (0xe0, LoadHighAddressFromA(value)),
            (0xf0, LoadAFromHighAddress(value)),
            (0xe8, AddSp(disp)),
            (0xf8, LoadHlFromSpPlus(disp)),
        ] {
            emit(&[code, value], i);
        }
        if value != 0 {
            // The documented two-byte STOP in the strict profile.
            reject::<Sm83>(0x4000, &[0x10, value]);
        }
    }
    for word in 0..=u16::MAX {
        let [lo, hi] = word.to_le_bytes();
        let pair = |op, i| emit(&[op, lo, hi], i);
        for (n, r) in (0..).zip([R::Bc, R::De, R::Hl, R::Sp]) {
            pair(1 | n << 4, Load16Immediate(r, word));
        }
        for (n, c) in (0..).zip([Nz, Z, Nc, sm83::Condition::C]) {
            pair(0xc2 | n << 3, JumpIf(c, word));
            pair(0xc4 | n << 3, CallIf(c, word));
        }
        pair(0x08, LoadAddressFromSp(word));
        pair(0xc3, Jump(word));
        pair(0xcd, Call(word));
        pair(0xea, LoadAddressFromA(word));
        pair(0xfa, LoadAFromAddress(word));
    }
    for op in [
        0xd3, 0xdb, 0xdd, 0xe3, 0xe4, 0xeb, 0xec, 0xed, 0xf4, 0xfc, 0xfd,
    ] {
        reject::<Sm83>(0x4000, &[op, 0, 0]);
    }
}

#[test]
pub(crate) fn z80_immediates_and_displaced_selectors() {
    use z80::{
        AluOperation::*, ByteOperand::*, Condition as Cc, IndexRegister::*, Instruction::*,
        Register16::*, Z80,
    };
    let emit = |bytes: &[u8], i| check::<Z80>(0x4000, bytes, i);
    for value in 0..=u8::MAX {
        let d = value as i8;
        for (n, r) in (0..).zip([B, C, D, E, H, L, IndirectHl, A]) {
            emit(&[6 | n << 3, value], LdRImm(r, value));
        }
        for (n, op) in (0..).zip([Add, Adc, Sub, Sbc, And, Xor, Or, Cp]) {
            emit(&[0xc6 | n << 3, value], AluImm(op, value));
        }
        for (n, c) in (0..).zip([Cc::Nz, Cc::Z, Cc::Nc, Cc::C]) {
            emit(&[0x20 | n << 3, value], JrCond(c, d));
        }
        emit(&[0x10, value], Djnz(d));
        emit(&[0x18, value], Jr(d));
        emit(&[0xd3, value], OutPortA(value));
        emit(&[0xdb, value], InAPort(value));
        for (p, index) in [(0xdd, Ix), (0xfd, Iy)] {
            for imm in 0..=u8::MAX {
                emit(&[p, 0x36, value, imm], LdIxDispImm(index, d, imm));
            }
            // Only field 110 addresses memory. SLL is undocumented.
            for opcode in 0..=u8::MAX {
                if opcode & 7 != 6 || opcode == 0x36 {
                    reject::<Z80>(0x4000, &[p, 0xcb, value, opcode]);
                }
            }
        }
    }
    for word in 0..=u16::MAX {
        let [lo, hi] = word.to_le_bytes();
        let pair = |op, i| emit(&[op, lo, hi], i);
        for (n, r) in (0..).zip([Bc, De, Hl, Sp]) {
            pair(1 | n << 4, LdRRImm(r, word));
            emit(&[0xed, 0x43 | n << 4, lo, hi], LdAddrRR(word, r));
            emit(&[0xed, 0x4b | n << 4, lo, hi], LdRRAddr(r, word));
        }
        for (n, c) in (0..).zip([Cc::Nz, Cc::Z, Cc::Nc, Cc::C, Cc::Po, Cc::Pe, Cc::P, Cc::M]) {
            pair(0xc2 | n << 3, JpCond(c, word));
            pair(0xc4 | n << 3, CallCond(c, word));
        }
        pair(0x22, LdAddrHL(word));
        pair(0x2a, LdHLAddr(word));
        pair(0x32, LdAddrA(word));
        pair(0x3a, LdAAddr(word));
        pair(0xc3, Jp(word));
        pair(0xcd, Call(word));
        for (p, index) in [(0xdd, Ix), (0xfd, Iy)] {
            emit(&[p, 0x21, lo, hi], LdIxImm(index, word));
            emit(&[p, 0x22, lo, hi], LdAddrIx(word, index));
            emit(&[p, 0x2a, lo, hi], LdIxAddr(index, word));
        }
    }
}
