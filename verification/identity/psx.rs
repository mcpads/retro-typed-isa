//! R30xx manual, Appendix A and PSX-SPX, "GTE Command Encoding" and
//! "GTE Command Summary". The six-bit function selects the operation.
//! https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf
//! https://psx-spx.consoledev.net/geometrytransformationenginegte/
use super::check;
use psx_r3000a::{GteCommand, Instruction as I, PsxR3000A, Register};

#[path = "../mips/gte.rs"]
mod gte;

fn word(bits: u32, ins: I) {
    check::<PsxR3000A>(0x8001_0000, &bits.to_le_bytes(), ins);
}

#[test]
pub(crate) fn gte_real_and_fake_commands() {
    for (fun, opcode) in gte::COMMANDS {
        // The five-bit fake opcode, sf, mx, v and cv are contiguous.
        // Bits 12..11 and 9..6 remain clear. The limit bit is bit 10.
        for fields in 0..4096u32 {
            for limit_unsigned in [false, true] {
                let command = GteCommand {
                    opcode,
                    fake: (fields / 128) as u8,
                    shift_fraction: fields & 64 != 0,
                    matrix: ((fields / 16) % 4) as u8,
                    vector: ((fields / 4) % 4) as u8,
                    control_vector: (fields % 4) as u8,
                    limit_unsigned,
                };
                word(
                    0x4a00_0000 | fields << 13 | u32::from(limit_unsigned) << 10 | fun,
                    I::Gte(command),
                );
            }
        }
    }
}

#[test]
fn integer_and_coprocessor_fields() {
    for s in 0..32u32 {
        let rs = Register::new(s as u8).unwrap();
        for t in 0..32u32 {
            let rt = Register::new(t as u8).unwrap();
            let pair = s << 21 | t << 16;
            let rd = s as u8;
            for (head, ins) in [
                (0x4000_0000, I::Mfc0 { rt, rd }),
                (0x4080_0000, I::Mtc0 { rt, rd }),
                (0x4800_0000, I::Mfc2 { rt, rd }),
                (0x4880_0000, I::Mtc2 { rt, rd }),
                (0x4840_0000, I::Cfc2 { rt, rd }),
                (0x48c0_0000, I::Ctc2 { rt, rd }),
            ] {
                let bits = head | t << 16 | s << 11;
                if head >> 26 == 0x10 && matches!(rd, 0..=2 | 4 | 10) {
                    // PSX-SPX, reserved virtual memory selectors.
                    crate::pair::reject::<PsxR3000A>(0x8001_0000, &bits.to_le_bytes());
                    assert!(psx_r3000a::encode_word(&ins, 0x8001_0000).is_err());
                } else {
                    word(bits, ins);
                }
            }
            let base = rs;
            let offset = -0x3c57;
            for (op, ins) in [
                (0x20, I::Lb { rt, base, offset }),
                (0x21, I::Lh { rt, base, offset }),
                (0x22, I::Lwl { rt, base, offset }),
                (0x23, I::Lw { rt, base, offset }),
                (0x24, I::Lbu { rt, base, offset }),
                (0x25, I::Lhu { rt, base, offset }),
                (0x26, I::Lwr { rt, base, offset }),
                (0x28, I::Sb { rt, base, offset }),
                (0x29, I::Sh { rt, base, offset }),
                (0x2a, I::Swl { rt, base, offset }),
                (0x2b, I::Sw { rt, base, offset }),
                (0x2e, I::Swr { rt, base, offset }),
                (
                    0x32,
                    I::Lwc2 {
                        rt: t as u8,
                        base,
                        offset,
                    },
                ),
                (
                    0x3a,
                    I::Swc2 {
                        rt: t as u8,
                        base,
                        offset,
                    },
                ),
            ] {
                word(op << 26 | pair | 0xc3a9, ins);
            }
            for (fun, ins) in [
                (24, I::Mult { rs, rt }),
                (25, I::Multu { rs, rt }),
                (26, I::Div { rs, rt }),
                (27, I::Divu { rs, rt }),
            ] {
                word(pair | fun, ins);
            }
            for d in 0..32u32 {
                let rd = Register::new(d as u8).unwrap();
                let bits = pair | d << 11;
                for (fun, ins) in [
                    (4, I::Sllv { rd, rt, rs }),
                    (6, I::Srlv { rd, rt, rs }),
                    (7, I::Srav { rd, rt, rs }),
                    (0x20, I::Add { rd, rs, rt }),
                    (0x21, I::Addu { rd, rs, rt }),
                    (0x22, I::Sub { rd, rs, rt }),
                    (0x23, I::Subu { rd, rs, rt }),
                    (0x24, I::And { rd, rs, rt }),
                    (0x25, I::Or { rd, rs, rt }),
                    (0x26, I::Xor { rd, rs, rt }),
                    (0x27, I::Nor { rd, rs, rt }),
                    (0x2a, I::Slt { rd, rs, rt }),
                    (0x2b, I::Sltu { rd, rs, rt }),
                ] {
                    word(bits | fun, ins);
                }
            }
        }
    }
}
