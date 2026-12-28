//! 750CL A-1. Compare's L=1 is invalid on these 32-bit processors.
//! Gekko Ch. 12 (cmpi, cmpli, lmw, integer and floating updates).
use super::{I, Instruction, O, bit, both, constrained, f, field, g, p, reject};

pub(super) fn options(n: u32) -> O {
    O::BranchOptions(p::BranchOptions::new(n as u8).unwrap())
}

pub(super) fn trap(n: u32) -> O {
    O::TrapCondition(p::TrapCondition::new(n as u8).unwrap())
}

pub(super) fn index(n: u32) -> O {
    O::ShiftOrMaskBit(p::BitIndex::new(n as u8).unwrap())
}

fn branch(op: u32, d: u32, a: u32, word: u32) {
    // Use a nonzero PC so the two AA settings give different targets
    // including forward wrap through address zero. CIA is the branch PC.
    let pc = 0xffff_f000u32;
    let absolute = word & 2 != 0;
    let flags = p::InstructionModifiers {
        link: word & 1 != 0,
        absolute,
        ..Default::default()
    };
    let range = if op == 16 { 1 << 16 } else { 1 << 26 };
    let displacement = (word % range) & !3;
    let signed = if displacement < range / 2 {
        displacement
    } else {
        displacement.wrapping_sub(range)
    };
    let target = O::BranchTarget(if absolute {
        signed
    } else {
        pc.wrapping_add(signed)
    });
    let ins = if op == 16 {
        Instruction::with_modifiers(I::Bc, flags, [options(d), bit(a), target])
    } else {
        Instruction::with_modifiers(I::B, flags, [target])
    };
    both(pc, word, ins.unwrap());
}

fn word(op: u32, d: u32, a: u32, low: u32) {
    let word = op << 26 | d << 21 | a << 16 | low;
    let signed = O::SignedImmediate(low as i16);
    let unsigned = O::UnsignedImmediate(low as u16);
    let imm = |form| constrained(word, form, [g(d), g(a), signed], true);
    match op {
        3 => constrained(word, I::Twi, [trap(d), g(a), signed], true),
        7 => imm(I::Mulli),
        8 => imm(I::Subfic),
        10 if d % 4 == 0 => constrained(word, I::Cmpli, [field(d), g(a), unsigned], true),
        11 if d % 4 == 0 => constrained(word, I::Cmpi, [field(d), g(a), signed], true),
        12 => imm(I::Addic),
        13 => imm(I::Addic_),
        14 => imm(I::Addi),
        15 => imm(I::Addis),
        16 | 18 => branch(op, d, a, word),
        17 if word == (17 << 26) + 2 => constrained(word, I::Sc, [], true),
        20 | 21 | 23 => {
            let form = match op {
                20 => I::Rlwimi,
                21 => I::Rlwinm,
                23 => I::Rlwnm,
                _ => unreachable!(),
            };
            let count = if op == 23 {
                g(low >> 11)
            } else {
                index(low >> 11)
            };
            let modifiers = p::InstructionModifiers {
                record: low & 1 != 0,
                ..Default::default()
            };
            let operands = [
                g(a),
                g(d),
                count,
                index((low >> 6) % 32),
                index((low >> 1) % 32),
            ];
            both(
                0,
                word,
                Instruction::with_modifiers(form, modifiers, operands).unwrap(),
            );
        }
        24..=29 => {
            let form =
                [I::Ori, I::Oris, I::Xori, I::Xoris, I::Andi_, I::Andis_][(op - 24) as usize];
            constrained(word, form, [g(a), g(d), unsigned], true);
        }
        32..=55 => {
            let form = [
                I::Lwz,
                I::Lwzu,
                I::Lbz,
                I::Lbzu,
                I::Stw,
                I::Stwu,
                I::Stb,
                I::Stbu,
                I::Lhz,
                I::Lhzu,
                I::Lha,
                I::Lhau,
                I::Sth,
                I::Sthu,
                I::Lmw,
                I::Stmw,
                I::Lfs,
                I::Lfsu,
                I::Lfd,
                I::Lfdu,
                I::Stfs,
                I::Stfsu,
                I::Stfd,
                I::Stfdu,
            ][(op - 32) as usize];
            let reg = if op < 48 { g(d) } else { f(d) };
            let legal = match op {
                33 | 35 | 41 | 43 => a != 0 && d != a,
                37 | 39 | 45 | 49 | 51 | 53 | 55 => a != 0,
                46 => a < d,
                _ => true,
            };
            constrained(word, form, [reg, O::MemoryOffset(low as i16), g(a)], legal);
        }
        4 | 19 | 31 | 56 | 57 | 59..=61 | 63 => unreachable!("different encoding group"),
        _ => reject(word),
    }
}

pub(crate) fn primary(full: bool) {
    for op in 0..64 {
        if matches!(op, 4 | 19 | 31 | 56 | 57 | 59..=61 | 63) {
            continue;
        }
        for d in 0..32 {
            for a in 0..32 {
                let visit = |low| word(op, d, a, low);
                if full || (d == 0 && a == 31) {
                    (0..=65535).for_each(visit);
                } else {
                    [0, 1, 2, 3, 4, 0x1000, 0x7ffc, 0x8000, 0xfffc, 0xffff]
                        .into_iter()
                        .for_each(visit);
                }
            }
        }
    }
}
