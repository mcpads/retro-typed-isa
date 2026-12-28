//! EE Core Instruction Set Manual 6.0 §7.1. Separate products
//! cover the entire COP1 and COP2 spaces in the routine modes test.
use super::{PC, check, jump, primary, relative};
use r5900::{
    self as v, GeneralRegister as G,
    InstructionForm::{self as Form, *},
    Operands as O, R5900,
};
use typed_isa_core::TypedIsa;

#[path = "ee/control.rs"]
mod control;
#[path = "ee/register.rs"]
mod register;

fn expected(word: u32, s: u32, t: u32, low: u16) -> Option<(Form, O)> {
    let left = G::new(s as u8).unwrap();
    let right = G::new(t as u8).unwrap();
    let target = relative(low);
    let base = left;
    let offset = low as i16;
    let mem = |form| {
        (
            form,
            O::MemoryGeneral {
                register: right,
                base,
                offset,
            },
        )
    };
    let one = |form| {
        (
            form,
            O::BranchOne {
                source: left,
                target,
            },
        )
    };
    let branch = |form| {
        (
            form,
            O::BranchTwo {
                left,
                right,
                target,
            },
        )
    };
    let imm = |form| {
        (
            form,
            O::SignedImmediate {
                destination: right,
                source: left,
                immediate: offset,
            },
        )
    };
    let logical = |form| {
        (
            form,
            O::UnsignedImmediate {
                destination: right,
                source: left,
                immediate: low,
            },
        )
    };
    let op = word >> 26;
    Some(match op {
        0 | 28 => return register::registers(word, left, right, low),
        1 => match t {
            0 => one(Bltz),
            1 => one(Bgez),
            2 => one(Bltzl),
            3 => one(Bgezl),
            8..=12 | 14 => {
                let form = match t {
                    8 => Tgei,
                    9 => Tgeiu,
                    10 => Tlti,
                    11 => Tltiu,
                    12 => Teqi,
                    14 => Tnei,
                    _ => unreachable!(),
                };
                (
                    form,
                    O::TrapImmediate {
                        source: left,
                        immediate: offset,
                    },
                )
            }
            16 => one(Bltzal),
            17 => one(Bgezal),
            18 => one(Bltzall),
            19 => one(Bgezall),
            24 | 25 => (
                if t == 24 { Mtsab } else { Mtsah },
                O::SourceImmediate {
                    source: left,
                    immediate: low,
                },
            ),
            _ => return None,
        },
        2 | 3 => (
            if op == 2 { J } else { Jal },
            O::Jump { target: jump(word) },
        ),
        4 => branch(Beq),
        5 => branch(Bne),
        6 if t == 0 => one(Blez),
        7 if t == 0 => one(Bgtz),
        8 => imm(Addi),
        9 => imm(Addiu),
        10 => imm(Slti),
        11 => imm(Sltiu),
        12 => logical(Andi),
        13 => logical(Ori),
        14 => logical(Xori),
        15 if s == 0 => (
            Lui,
            O::LoadUpper {
                destination: right,
                immediate: low,
            },
        ),
        16 => return control::cop0(s, t, low),
        17 | 18 => unreachable!("COP1 and COP2 have their own products"),
        20 => branch(Beql),
        21 => branch(Bnel),
        22 if t == 0 => one(Blezl),
        23 if t == 0 => one(Bgtzl),
        24 => imm(Daddi),
        25 => imm(Daddiu),
        26 => mem(Ldl),
        27 => mem(Ldr),
        30 => mem(Lq),
        31 => mem(Sq),
        32 => mem(Lb),
        33 => mem(Lh),
        34 => mem(Lwl),
        35 => mem(Lw),
        36 => mem(Lbu),
        37 => mem(Lhu),
        38 => mem(Lwr),
        39 => mem(Lwu),
        40 => mem(Sb),
        41 => mem(Sh),
        42 => mem(Swl),
        43 => mem(Sw),
        44 => mem(Sdl),
        45 => mem(Sdr),
        46 => mem(Swr),
        47 => (control::cache(t)?, O::Cache { base, offset }),
        49 | 57 => (
            if op == 49 { Lwc1 } else { Swc1 },
            O::FloatingMemory {
                floating: v::FloatingRegister::new(t as u8).unwrap(),
                base,
                offset,
            },
        ),
        51 => (
            Pref,
            O::Prefetch {
                hint: v::PrefetchHint::new(t as u8).unwrap(),
                base,
                offset,
            },
        ),
        54 | 62 => (
            if op == 54 { Lqc2 } else { Sqc2 },
            O::VectorMemory {
                vector: v::VectorFloatingRegister::new(t as u8).unwrap(),
                base,
                offset,
            },
        ),
        55 => mem(Ld),
        63 => mem(Sd),
        _ => return None,
    })
}

pub(crate) fn ee(full: bool) {
    for op in 0..64 {
        if matches!(op, 17 | 18) {
            continue;
        }
        primary(op, full || matches!(op, 0 | 16 | 28), |word, s, t, low| {
            let bytes = word.to_le_bytes();
            if let Some((form, operands)) = expected(word, s, t, low) {
                let typed = v::Instruction::new(form, operands).unwrap();
                check::<R5900>(PC, &bytes, typed);
            } else {
                let result = R5900::decode_one(&bytes, &PC);
                assert!(result.is_err(), "{word:08x} {result:?}");
            }
        });
    }
}
