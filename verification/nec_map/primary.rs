//! Native table C-1. A preferred accumulator or short return can have
//! a different size from the source. Near displacements stay relative.
use super::*;
use v30::{CallTarget, Condition as C, JmpTarget, LoopCondition as L, PortAddress as Port};
const CC: [C; 16] = [
    C::O,
    C::No,
    C::B,
    C::Nb,
    C::E,
    C::Ne,
    C::Be,
    C::A,
    C::S,
    C::Ns,
    C::P,
    C::Np,
    C::L,
    C::Ge,
    C::Le,
    C::G,
];

pub(super) fn verify(op: u8, full: bool) {
    match op {
        0x9a | 0xea => {
            // Each half of the far pointer varies with a different, fixed
            // partner. The byte order is offset, then segment.
            values(full, 2, |x| {
                for (seg, off) in [(x, 0x1729u16), (0xace5, x)] {
                    let [a, b] = off.to_le_bytes();
                    let [c, d] = seg.to_le_bytes();
                    let bytes = [op, a, b, c, d];
                    let i = if op == 0x9a {
                        I::Call {
                            target: CallTarget::Far { seg, off },
                        }
                    } else {
                        I::Jmp {
                            target: JmpTarget::Far { seg, off },
                        }
                    };
                    verify_pair(&bytes, &bytes, i, false);
                }
            });
        }
        0xc8 => values(full, 2, |frame_size| {
            let [lo, hi] = frame_size.to_le_bytes();
            for nesting_level in 0..=255 {
                let bytes = [op, lo, hi, nesting_level];
                verify_pair(
                    &bytes,
                    &bytes,
                    I::Enter {
                        frame_size,
                        nesting_level,
                    },
                    false,
                );
            }
        }),
        0xa0..=0xa3 | 0xd7 => {
            for prefix in segments() {
                values(full, if op == 0xd7 { 0 } else { 2 }, |address| {
                    let mut bytes = start(prefix, op);
                    let segment = prefix.map(|p| p.1);
                    let i = if op == 0xd7 {
                        if let Some(segment) = segment {
                            I::SegmentOverride {
                                segment,
                                instruction: Box::new(I::Xlat),
                            }
                        } else {
                            I::Xlat
                        }
                    } else {
                        bytes.extend(address.to_le_bytes());
                        let m =
                            Mem(Ea::new(segment, Base::Direct, Absolute(address), width(op))
                                .unwrap());
                        let a = reg(op, 0);
                        let (dest, src) = if op & 2 == 0 { (a, m) } else { (m, a) };
                        I::Mov { dest, src }
                    };
                    verify_pair(&bytes, &bytes, i, false);
                });
            }
        }
        _ => {
            let len = match op {
                0x00..=0x3f if matches!(op & 7, 4 | 5) => 1 + (op & 1),
                0x6a
                | 0x70..=0x7f
                | 0xa8
                | 0xb0..=0xb7
                | 0xcd
                | 0xd4
                | 0xd5
                | 0xe0..=0xe7
                | 0xeb => 1,
                0x68 | 0xa9 | 0xb8..=0xbf | 0xc2 | 0xca | 0xe8 | 0xe9 => 2,
                _ => 0,
            };
            values(full, len, |v| {
                let [b, h] = v.to_le_bytes();
                let bytes = &[op, b, h][..1 + len as usize];
                let canonical = match (op, v) {
                    (0xc2, 0) => &[0xc3][..],
                    (0xca, 0) => &[0xcb],
                    (0xcd, 3) => &[0xcc],
                    _ => bytes,
                };
                verify_pair(bytes, canonical, direct(op, v), false);
            });
        }
    }
}

fn direct(op: u8, v: u16) -> I {
    let b = v as u8;
    let target = b as i8;
    let rw = reg(1, op & 7);
    let port = if op & 8 == 0 { Port::Imm8(b) } else { Port::Dx };
    match op {
        0x00..=0x3f if matches!(op & 7, 4 | 5) => alu(op >> 3, reg(op, 0), immediate(width(op), v)),
        0x06 | 0x0e | 0x16 | 0x1e => I::Push {
            src: Sreg(SEGMENTS[(op >> 3) as usize].1),
        },
        0x07 | 0x17 | 0x1f => I::Pop {
            dest: Sreg(SEGMENTS[(op >> 3) as usize].1),
        },
        0x27 => I::Daa,
        0x2f => I::Das,
        0x37 => I::Aaa,
        0x3f => I::Aas,
        0x40..=0x47 => I::Inc { dest: rw },
        0x48..=0x4f => I::Dec { dest: rw },
        0x50..=0x57 => I::Push { src: rw },
        0x58..=0x5f => I::Pop { dest: rw },
        0x60 => I::Pusha,
        0x61 => I::Popa,
        0x68 => I::Push { src: Imm16(v) },
        0x6a => I::Push { src: Imm8(b) },
        0x6c => I::Insb,
        0x6d => I::Insw,
        0x6e => I::Outsb,
        0x6f => I::Outsw,
        0x70..=0x7f => I::Jcc {
            cond: CC[(op & 15) as usize],
            target,
        },
        0x90 => I::Nop,
        0x91..=0x97 => I::Xchg {
            a: reg(1, 0),
            b: rw,
        },
        0x98 => I::Cbw,
        0x99 => I::Cwd,
        0x9b => I::Wait,
        0x9c => I::Pushf,
        0x9d => I::Popf,
        0x9e => I::Sahf,
        0x9f => I::Lahf,
        0xa4 => I::Movsb,
        0xa5 => I::Movsw,
        0xa6 => I::Cmpsb,
        0xa7 => I::Cmpsw,
        0xa8 | 0xa9 => I::Test {
            a: reg(op, 0),
            b: immediate(width(op), v),
        },
        0xaa => I::Stosb,
        0xab => I::Stosw,
        0xac => I::Lodsb,
        0xad => I::Lodsw,
        0xae => I::Scasb,
        0xaf => I::Scasw,
        0xb0..=0xb7 => I::Mov {
            dest: reg(0, op & 7),
            src: Imm8(b),
        },
        0xb8..=0xbf => I::Mov {
            dest: rw,
            src: Imm16(v),
        },
        0xc2 | 0xc3 => I::Ret { pop: v },
        0xc9 => I::Leave,
        0xca | 0xcb => I::Retf { pop: v },
        0xcc => I::Int { vector: 3 },
        0xcd => I::Int { vector: b },
        0xce => I::Into,
        0xcf => I::Iret,
        0xd4 => I::Aam { base: b },
        0xd5 => I::Aad { base: b },
        0xe0..=0xe2 => I::Loop {
            condition: [L::NotEqual, L::Equal, L::Always][(op & 3) as usize],
            target,
        },
        0xe3 => I::Jcc {
            cond: C::Cxz,
            target,
        },
        0xe4 | 0xec => I::InAl { port },
        0xe5 | 0xed => I::InAx { port },
        0xe6 | 0xee => I::OutAl { port },
        0xe7 | 0xef => I::OutAx { port },
        0xe8 => I::Call {
            target: CallTarget::Rel16(v as i16),
        },
        0xe9 => I::Jmp {
            target: JmpTarget::Rel16(v as i16),
        },
        0xeb => I::Jmp {
            target: JmpTarget::Rel8(target),
        },
        0xf4 => I::Hlt,
        0xf5 => I::Cmc,
        0xf8 => I::Clc,
        0xf9 => I::Stc,
        0xfa => I::Cli,
        0xfb => I::Sti,
        0xfc => I::Cld,
        0xfd => I::Std,
        _ => panic!("unclassified primary {op:02x}"),
    }
}
