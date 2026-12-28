//! IDT R30xx Family Software Reference Manual, Appendix A. The console
//! profile uses COP0 moves and RFE, plus the transfers and GTE commands
//! in PSX-SPX, "GTE Command Encoding". Encoding alone makes no claim
//! that a link alias is restartable or that a COP0 register exists.
use super::{PC, check, jump, primary, relative};
use psx_r3000a::{GteCommand, GteOpcode, Instruction as I, PsxR3000A as P, Register as R};
use typed_isa_core::TypedIsa;

#[path = "gte.rs"]
mod gte;

const GTE: [Option<GteOpcode>; 64] = {
    let mut lookup = [None; 64];
    let mut i = 0;
    while i < gte::COMMANDS.len() {
        let (n, op) = gte::COMMANDS[i];
        assert!(lookup[n as usize].is_none());
        lookup[n as usize] = Some(op);
        i += 1;
    }
    lookup
};

fn command(word: u32) -> Option<I> {
    // The strict byte profile requires zero in the two padding
    // fields. The chip ignores them. Keep the five-bit fake opcode.
    if (word >> 11) % 4 != 0 || (word >> 6) % 16 != 0 {
        return None;
    }
    Some(I::Gte(GteCommand {
        opcode: GTE[(word % 64) as usize]?,
        fake: ((word >> 20) % 32) as u8,
        shift_fraction: word & (1 << 19) != 0,
        matrix: ((word >> 17) % 4) as u8,
        vector: ((word >> 15) % 4) as u8,
        control_vector: ((word >> 13) % 4) as u8,
        limit_unsigned: word & (1 << 10) != 0,
    }))
}

fn special(word: u32, rs: R, rt: R, rd: R) -> Option<I> {
    let shift = ((word / 64) % 32) as u8;
    let code = word / 64;
    let zero = R::ZERO;
    Some(match word % 64 {
        0 if rs == zero => I::Sll { rd, rt, shift },
        2 if rs == zero => I::Srl { rd, rt, shift },
        3 if rs == zero => I::Sra { rd, rt, shift },
        12 => I::Syscall { code },
        13 => I::Break { code },
        _ if shift != 0 => return None,
        4 => I::Sllv { rd, rt, rs },
        6 => I::Srlv { rd, rt, rs },
        7 => I::Srav { rd, rt, rs },
        8 if rt == zero && rd == zero => I::Jr { rs },
        9 if rt == zero => I::Jalr { rd, rs },
        16 if rs == zero && rt == zero => I::Mfhi { rd },
        17 if rt == zero && rd == zero => I::Mthi { rs },
        18 if rs == zero && rt == zero => I::Mflo { rd },
        19 if rt == zero && rd == zero => I::Mtlo { rs },
        24 if rd == zero => I::Mult { rs, rt },
        25 if rd == zero => I::Multu { rs, rt },
        26 if rd == zero => I::Div { rs, rt },
        27 if rd == zero => I::Divu { rs, rt },
        32 => I::Add { rd, rs, rt },
        33 => I::Addu { rd, rs, rt },
        34 => I::Sub { rd, rs, rt },
        35 => I::Subu { rd, rs, rt },
        36 => I::And { rd, rs, rt },
        37 => I::Or { rd, rs, rt },
        38 => I::Xor { rd, rs, rt },
        39 => I::Nor { rd, rs, rt },
        42 => I::Slt { rd, rs, rt },
        43 => I::Sltu { rd, rs, rt },
        _ => return None,
    })
}

fn expected(word: u32, s: u32, t: u32, low: u16) -> Option<I> {
    let rs = R::new(s as u8).unwrap();
    let rt = R::new(t as u8).unwrap();
    let rd = (low / 2048) as u8;
    let immediate = low as i16;
    let base = rs;
    let offset = immediate;
    let target = relative(low);
    Some(match word >> 26 {
        0 => return special(word, rs, rt, R::new(rd).unwrap()),
        1 => match t {
            0 => I::Bltz { rs, target },
            1 => I::Bgez { rs, target },
            16 => I::Bltzal { rs, target },
            17 => I::Bgezal { rs, target },
            _ => return None,
        },
        2 => I::J { target: jump(word) },
        3 => I::Jal { target: jump(word) },
        4 => I::Beq { rs, rt, target },
        5 => I::Bne { rs, rt, target },
        6 if t == 0 => I::Blez { rs, target },
        7 if t == 0 => I::Bgtz { rs, target },
        8 => I::Addi { rt, rs, immediate },
        9 => I::Addiu { rt, rs, immediate },
        10 => I::Slti { rt, rs, immediate },
        11 => I::Sltiu { rt, rs, immediate },
        12 => I::Andi {
            rt,
            rs,
            immediate: low,
        },
        13 => I::Ori {
            rt,
            rs,
            immediate: low,
        },
        14 => I::Xori {
            rt,
            rs,
            immediate: low,
        },
        15 if s == 0 => I::Lui { rt, immediate: low },
        16 if word == 0x4200_0010 => I::Rfe,
        16 if low % 2048 == 0 && matches!(rd,3|5..=9|11..=31) => match s {
            0 => I::Mfc0 { rt, rd },
            4 => I::Mtc0 { rt, rd },
            _ => return None,
        },
        18 if s >= 16 => return command(word),
        18 if low % 2048 == 0 => match s {
            0 => I::Mfc2 { rt, rd },
            2 => I::Cfc2 { rt, rd },
            4 => I::Mtc2 { rt, rd },
            6 => I::Ctc2 { rt, rd },
            _ => return None,
        },
        32 => I::Lb { rt, base, offset },
        33 => I::Lh { rt, base, offset },
        34 => I::Lwl { rt, base, offset },
        35 => I::Lw { rt, base, offset },
        36 => I::Lbu { rt, base, offset },
        37 => I::Lhu { rt, base, offset },
        38 => I::Lwr { rt, base, offset },
        40 => I::Sb { rt, base, offset },
        41 => I::Sh { rt, base, offset },
        42 => I::Swl { rt, base, offset },
        43 => I::Sw { rt, base, offset },
        46 => I::Swr { rt, base, offset },
        50 => I::Lwc2 {
            rt: t as u8,
            base,
            offset,
        },
        58 => I::Swc2 {
            rt: t as u8,
            base,
            offset,
        },
        _ => return None,
    })
}

pub(crate) fn psx(full: bool) {
    for op in 0..64 {
        primary(op, full || matches!(op, 0 | 16 | 18), |word, s, t, low| {
            let bytes = word.to_le_bytes();
            if let Some(i) = expected(word, s, t, low) {
                check::<P>(PC, &bytes, i);
            } else {
                assert!(P::decode_one(&bytes, &PC).is_err(), "{word:08x}");
            }
        });
    }
}
