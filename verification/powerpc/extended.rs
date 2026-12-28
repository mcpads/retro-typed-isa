//! IBM 750CL Appendix A, primary opcodes 19 and 31.
//! Gekko Chapter 12, especially Tables 12-6..8, lswx and lswi.
use super::primary::{index, options, trap};
use super::{I, Instruction, O, bit, both, constrained, f, field, g, p, reject, spr};

fn xl(d: u32, a: u32, b: u32, tail: u32) {
    let word = 19 << 26 | d << 21 | a << 16 | b << 11 | tail;
    let xo = tail / 2;
    if matches!(xo, 16 | 528) && b == 0 {
        let form = if xo == 16 { I::Bclr } else { I::Bcctr };
        let flags = p::InstructionModifiers {
            link: tail % 2 == 1,
            ..Default::default()
        };
        let ins = Instruction::with_modifiers(form, flags, [options(d), bit(a)]);
        // A CTR target cannot decrement CTR. BO's z fields are ignored.
        if xo == 528 && d & 4 == 0 {
            assert!(ins.is_err());
            return reject(word);
        }
        return both(0, word, ins.unwrap());
    }
    if tail % 2 == 1 {
        return reject(word);
    }
    let logic = |form| constrained(word, form, [bit(d), bit(a), bit(b)], true);
    match xo {
        0 if d % 4 == 0 && a % 4 == 0 && b == 0 => {
            constrained(word, I::Mcrf, [field(d), field(a)], true)
        }
        33 => logic(I::Crnor),
        50 if d | a | b == 0 => constrained(word, I::Rfi, [], true),
        129 => logic(I::Crandc),
        150 if d | a | b == 0 => constrained(word, I::Isync, [], true),
        193 => logic(I::Crxor),
        225 => logic(I::Crnand),
        257 => logic(I::Crand),
        289 => logic(I::Creqv),
        417 => logic(I::Crorc),
        449 => logic(I::Cror),
        _ => reject(word),
    }
}

fn x(d: u32, a: u32, b: u32, tail: u32) {
    let word = 31 << 26 | d << 21 | a << 16 | b << 11 | tail;
    let xo = tail / 2;
    let rc = tail % 2 == 1;
    let arith = |form, operands: &[O], overflow| {
        let flags = p::InstructionModifiers {
            record: rc,
            overflow,
            ..Default::default()
        };
        both(
            0,
            word,
            Instruction::with_modifiers(form, flags, operands).unwrap(),
        );
    };
    let three = |form| arith(form, &[g(d), g(a), g(b)], xo >= 512);
    let two = |form| arith(form, &[g(d), g(a)], xo >= 512);
    let logic = |form| arith(form, &[g(a), g(d), g(b)], false);
    let extend = |form| arith(form, &[g(a), g(d)], false);
    // Nine-bit XO forms admit OE independently of Rc.
    match xo {
        8 | 520 => three(I::Subfc),
        10 | 522 => three(I::Addc),
        40 | 552 => three(I::Subf),
        104 | 616 if b == 0 => two(I::Neg),
        136 | 648 => three(I::Subfe),
        138 | 650 => three(I::Adde),
        200 | 712 if b == 0 => two(I::Subfze),
        202 | 714 if b == 0 => two(I::Addze),
        232 | 744 if b == 0 => two(I::Subfme),
        234 | 746 if b == 0 => two(I::Addme),
        235 | 747 => three(I::Mullw),
        266 | 778 => three(I::Add),
        459 | 971 => three(I::Divwu),
        491 | 1003 => three(I::Divw),
        11 => three(I::Mulhwu),
        75 => three(I::Mulhw),
        24 => logic(I::Slw),
        26 if b == 0 => extend(I::Cntlzw),
        28 => logic(I::And),
        60 => logic(I::Andc),
        124 => logic(I::Nor),
        284 => logic(I::Eqv),
        316 => logic(I::Xor),
        412 => logic(I::Orc),
        444 => logic(I::Or),
        476 => logic(I::Nand),
        536 => logic(I::Srw),
        792 => logic(I::Sraw),
        824 => arith(I::Srawi, &[g(a), g(d), index(b)], false),
        922 if b == 0 => extend(I::Extsh),
        954 if b == 0 => extend(I::Extsb),
        150 if rc => constrained(word, I::Stwcx_, [g(d), g(a), g(b)], true),
        _ if rc => reject(word),
        _ => fixed(word, d, a, b, xo),
    }
}

fn fixed(word: u32, d: u32, a: u32, b: u32, xo: u32) {
    let load = |form| constrained(word, form, [g(d), g(a), g(b)], a != 0 && d != a);
    let store = |form| constrained(word, form, [g(d), g(a), g(b)], a != 0);
    let mem = |form| constrained(word, form, [g(d), g(a), g(b)], true);
    let fp = |form, update: bool| constrained(word, form, [f(d), g(a), g(b)], !update || a != 0);
    let cache = |form| constrained(word, form, [g(a), g(b)], true);
    let sr = || O::SegmentRegister(p::SegmentRegister::new(a as u8).unwrap());
    match xo {
        0 if d % 4 == 0 => constrained(word, I::Cmp, [field(d), g(a), g(b)], true),
        4 => constrained(word, I::Tw, [trap(d), g(a), g(b)], true),
        19 if a | b == 0 => constrained(word, I::Mfcr, [g(d)], true),
        20 => mem(I::Lwarx),
        23 => mem(I::Lwzx),
        32 if d % 4 == 0 => constrained(word, I::Cmpl, [field(d), g(a), g(b)], true),
        54 if d == 0 => cache(I::Dcbst),
        55 => load(I::Lwzux),
        83 if a | b == 0 => constrained(word, I::Mfmsr, [g(d)], true),
        86 if d == 0 => cache(I::Dcbf),
        87 => mem(I::Lbzx),
        119 => load(I::Lbzux),
        144 if a < 16 && b % 2 == 0 => {
            let mask = p::ConditionRegisterMask::new((a * 16 + b / 2) as u8);
            constrained(word, I::Mtcrf, [O::ConditionRegisterMask(mask), g(d)], true);
        }
        146 if a | b == 0 => constrained(word, I::Mtmsr, [g(d)], true),
        151 => mem(I::Stwx),
        183 => store(I::Stwux),
        210 if a < 16 && b == 0 => constrained(word, I::Mtsr, [sr(), g(d)], true),
        215 => mem(I::Stbx),
        242 if a == 0 => constrained(word, I::Mtsrin, [g(d), g(b)], true),
        246 if d == 0 => cache(I::Dcbtst),
        247 => store(I::Stbux),
        278 if d == 0 => cache(I::Dcbt),
        279 => mem(I::Lhzx),
        306 if d | a == 0 => constrained(word, I::Tlbie, [g(b)], true),
        310 => mem(I::Eciwx),
        311 => load(I::Lhzux),
        339 | 371 | 467 => spr::verify(d, a + 32 * b, xo),
        343 => mem(I::Lhax),
        375 => load(I::Lhaux),
        407 => mem(I::Sthx),
        438 => mem(I::Ecowx),
        439 => store(I::Sthux),
        470 if d == 0 => cache(I::Dcbi),
        512 if d % 4 == 0 && a | b == 0 => constrained(word, I::Mcrxr, [field(d)], true),
        // Only the first GPR is statically known in lswx. XER[BC] is runtime state.
        533 => constrained(word, I::Lswx, [g(d), g(a), g(b)], d != a && d != b),
        534 => mem(I::Lwbrx),
        535 => fp(I::Lfsx, false),
        566 if d | a | b == 0 => constrained(word, I::Tlbsync, [], true),
        567 => fp(I::Lfsux, true),
        595 if a < 16 && b == 0 => constrained(word, I::Mfsr, [g(d), sr()], true),
        597 | 725 => {
            let n = if b == 0 { 32 } else { b };
            let count = p::StringByteCount::new(n as u8).unwrap();
            let form = if xo == 597 { I::Lswi } else { I::Stswi };
            let writes_base = (0..n).any(|byte| (d + byte / 4) % 32 == a);
            constrained(
                word,
                form,
                [g(d), g(a), O::StringByteCount(count)],
                xo == 725 || !writes_base,
            );
        }
        598 if d | a | b == 0 => constrained(word, I::Sync, [], true),
        599 => fp(I::Lfdx, false),
        631 => fp(I::Lfdux, true),
        659 if a == 0 => constrained(word, I::Mfsrin, [g(d), g(b)], true),
        661 => mem(I::Stswx),
        662 => mem(I::Stwbrx),
        663 => fp(I::Stfsx, false),
        695 => fp(I::Stfsux, true),
        727 => fp(I::Stfdx, false),
        759 => fp(I::Stfdux, true),
        790 => mem(I::Lhbrx),
        854 if d | a | b == 0 => constrained(word, I::Eieio, [], true),
        918 => mem(I::Sthbrx),
        982 if d == 0 => cache(I::Icbi),
        983 => fp(I::Stfiwx, false),
        1014 if d == 0 => cache(I::Dcbz),
        _ => reject(word),
    }
}

pub(crate) fn extended(full: bool) {
    for d in 0..32 {
        for a in 0..32 {
            for b in 0..32 {
                if full || ([0, 1, 31].contains(&a) && [0, 4, 31].contains(&b)) {
                    for tail in 0..2048 {
                        x(d, a, b, tail);
                        xl(d, a, b, tail);
                    }
                } else {
                    for xo in [16, 528] {
                        for link in 0..=1 {
                            xl(d, a, b, 2 * xo + link);
                        }
                    }
                    for xo in [
                        55, 119, 183, 247, 311, 339, 371, 375, 439, 467, 533, 567, 597, 631, 695,
                        725, 759,
                    ] {
                        x(d, a, b, 2 * xo);
                    }
                }
            }
        }
    }
}
