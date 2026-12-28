//! Table C-2 and individual formats in ch. 2. Keep the form decision
//! independent of the canonical byte choice.
use super::*;
use v30::{
    CallTarget, EscapeOpcode, ExternalRegister, FloatingPointOperand as F, Fpo2Opcode, JmpTarget,
    ShiftCount, SignedImmediate,
};

pub(super) fn verify(op: u8, full: bool) {
    for prefix in segments() {
        for mr in 0u8..=255 {
            let mut bytes = start(prefix, op);
            let pos = bytes.len() - 1;
            bytes.push(mr);
            if prefix.is_some() && mr >= 0xc0 {
                invalid(&bytes);
                continue;
            }
            let size = match op {
                0x62 | 0x66 | 0x67 | 0x8c..=0x8f | 0xc4 | 0xc5 | 0xd8..=0xdf => Word,
                _ => width(op),
            };
            let x = rm(&mut bytes, prefix, mr, size);
            let n = (mr >> 3) & 7;
            let len = match (op, n) {
                (0x6b | 0x80 | 0x82 | 0x83 | 0xc0 | 0xc1, _) | (0xc6 | 0xf6, 0) => 1,
                (0x69 | 0x81, _) | (0xc7 | 0xf7, 0) => 2,
                _ => 0,
            };
            let body = bytes.len();
            values(full, len, |v| {
                bytes.extend(&v.to_le_bytes()[..len as usize]);
                if let Some(i) = instruction(op, mr, x.clone(), v) {
                    let mut preferred = bytes.clone();
                    canonical(&mut preferred, pos, op, mr, v);
                    verify_pair(&bytes, &preferred, i, matches!(op, 0x66 | 0x67));
                } else {
                    invalid(&bytes);
                }
                bytes.truncate(body);
            });
        }
    }
}

fn memory(x: Operand) -> Option<Ea> {
    match x {
        Mem(e) => Some(e),
        _ => None,
    }
}

fn instruction(op: u8, mr: u8, x: Operand, v: u16) -> Option<I> {
    let n = (mr >> 3) & 7;
    let rw = WORD[n as usize];
    let y = reg(op, n);
    let b = v as u8;
    Some(match op {
        0x00..=0x3b | 0x88..=0x8b => {
            let (dest, src) = if op & 2 == 0 { (x, y) } else { (y, x) };
            if op >= 0x88 {
                I::Mov { dest, src }
            } else {
                alu(op >> 3, dest, src)
            }
        }
        0x62 => I::Bound {
            index: rw,
            bounds: memory(x)?,
        },
        0x66 | 0x67 | 0xd8..=0xdf => {
            let operand = if mr >= 0xc0 {
                F::Register(ExternalRegister::try_from(mr & 7).unwrap())
            } else {
                F::Memory(memory(x)?)
            };
            if op < 0xd8 {
                let operation = Fpo2Opcode::try_from((op - 0x66) * 8 + n).unwrap();
                I::Fpo2 { operation, operand }
            } else {
                let operation = EscapeOpcode::try_from((op - 0xd8) * 8 + n).unwrap();
                I::Esc { operation, operand }
            }
        }
        0x69 | 0x6b => I::ImulImmediate {
            dest: rw,
            src: x,
            immediate: if op == 0x69 {
                SignedImmediate::Word(v as i16)
            } else {
                SignedImmediate::Byte(b as i8)
            },
        },
        0x80..=0x83 => alu(
            n,
            x,
            if op == 0x83 {
                Imm16(b as i8 as u16)
            } else {
                immediate(width(op), v)
            },
        ),
        0x84 | 0x85 => I::Test { a: x, b: y },
        0x86 | 0x87 => I::Xchg { a: x, b: y },
        0x8c | 0x8e => {
            let s = SEGMENTS.get(n as usize)?.1;
            if op == 0x8c {
                I::Mov {
                    dest: x,
                    src: Sreg(s),
                }
            } else if s != S::CS {
                I::Mov {
                    dest: Sreg(s),
                    src: x,
                }
            } else {
                return None;
            }
        }
        0x8d => I::Lea {
            dest: rw,
            src: memory(x)?,
        },
        0x8f if n == 0 => I::Pop { dest: x },
        0xc0 | 0xc1 | 0xd0..=0xd3 => {
            let dest = x;
            let count = match op {
                0xc0 | 0xc1 => ShiftCount::Imm8(b),
                0xd0 | 0xd1 => ShiftCount::One,
                _ => ShiftCount::Cl,
            };
            match n {
                0 => I::Rol { dest, count },
                1 => I::Ror { dest, count },
                2 => I::Rcl { dest, count },
                3 => I::Rcr { dest, count },
                4 => I::Shl { dest, count },
                5 => I::Shr { dest, count },
                7 => I::Sar { dest, count },
                _ => return None,
            }
        }
        0xc4 => I::Les {
            dest: rw,
            src: memory(x)?,
        },
        0xc5 => I::Lds {
            dest: rw,
            src: memory(x)?,
        },
        0xc6 | 0xc7 if n == 0 => I::Mov {
            dest: x,
            src: immediate(width(op), v),
        },
        0xf6 | 0xf7 => match n {
            0 => I::Test {
                a: x,
                b: immediate(width(op), v),
            },
            2 => I::Not { dest: x },
            3 => I::Neg { dest: x },
            4 => I::Mul { src: x },
            5 => I::Imul { src: x },
            6 => I::Div { src: x },
            7 => I::Idiv { src: x },
            _ => return None,
        },
        0xfe | 0xff if n == 0 => I::Inc { dest: x },
        0xfe | 0xff if n == 1 => I::Dec { dest: x },
        0xff => match n {
            2 => I::Call {
                target: CallTarget::IndirectNear(x),
            },
            3 => I::Call {
                target: CallTarget::IndirectFar(memory(x)?),
            },
            4 => I::Jmp {
                target: JmpTarget::IndirectNear(x),
            },
            5 => I::Jmp {
                target: JmpTarget::IndirectFar(memory(x)?),
            },
            6 => I::Push { src: x },
            _ => return None,
        },
        _ => return None,
    })
}

// Preferred encoding is a property of this profile. An alias must
// retain its original bytes even if that preference changes.
fn canonical(out: &mut Vec<u8>, pos: usize, op: u8, mr: u8, v: u16) {
    let r = (mr >> 3) & 7;
    let m = mr & 7;
    let regs = mr >= 0xc0;
    let acc = regs && m == 0;
    let w = op & 1;
    let short = match op {
        0x00..=0x3b | 0x88..=0x8b if regs && op & 2 != 0 => {
            out[pos] = op - 2;
            out[pos + 1] = 0xc0 | m << 3 | r;
            return;
        }
        0x88..=0x8b if mr == 6 => {
            out[pos] = 0xa0 + ((op ^ 2) & 3);
            out.remove(pos + 1);
            return;
        }
        0x80..=0x83 | 0xf6 | 0xf7 if acc && (op < 0xf6 || r == 0) => {
            let base = if op >= 0xf6 { 0xa8 } else { r * 8 + 4 };
            out[pos] = base + w;
            out.remove(pos + 1);
            if op == 0x83 {
                out.push(if v >= 128 { 0xff } else { 0 });
            }
            return;
        }
        0x81 if i8::try_from(v as i16).is_ok() => {
            out[pos] = 0x83;
            out.pop();
            return;
        }
        0x82 => {
            out[pos] = 0x80;
            return;
        }
        0x87 if acc && r != 0 => 0x90 + r,
        0x8f if regs => 0x58 + m,
        0xc6 | 0xc7 if regs => {
            out[pos] = 0xb0 + 8 * w + m;
            out.remove(pos + 1);
            return;
        }
        0xff if regs && r <= 1 => 0x40 + 8 * r + m,
        0xff if regs && r == 6 => 0x50 + m,
        _ => return,
    };
    out[pos] = short;
    out.truncate(pos + 1);
}
