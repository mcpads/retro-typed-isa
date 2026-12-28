//! Gekko Appendix A and IBM 750CL, pp. 563–570.
//! The two profiles have independent public codecs, including SPR selection.
use super::check;
use powerpc_gekko_750cl::{
    self as p, Instruction, InstructionForm as I, Operand as O, PowerPc750Cl, PowerPcGekko,
};
use typed_isa_core::TypedIsa;

fn g(n: u32) -> O {
    O::GeneralRegister(p::GeneralRegister::new(n as u8).unwrap())
}
fn f(n: u32) -> O {
    O::FloatingRegister(p::FloatingRegister::new(n as u8).unwrap())
}

fn reject(word: u32) {
    let bytes = word.to_be_bytes();
    assert!(
        PowerPcGekko::decode_one(&bytes, &0).is_err(),
        "Gekko: {word:08x}"
    );
    assert!(
        PowerPc750Cl::decode_one(&bytes, &0).is_err(),
        "750CL: {word:08x}"
    );
}

fn both(pc: u32, word: u32, instruction: Instruction) {
    check::<PowerPcGekko>(pc, &word.to_be_bytes(), instruction.clone());
    check::<PowerPc750Cl>(pc, &word.to_be_bytes(), instruction);
}

fn constrained<const N: usize>(word: u32, form: I, operands: [O; N], legal: bool) {
    let instruction = Instruction::new(form, operands);
    if legal {
        both(0, word, instruction.unwrap());
    } else {
        assert!(instruction.is_err(), "{word:08x}: {instruction:?}");
        reject(word);
    }
}

fn quantization(wi: u32) -> (O, O) {
    use p::PairedSingleWidth::{Pair, Single};
    let width = if wi < 8 { Pair } else { Single };
    let index = p::QuantizationRegister::new((wi % 8) as u8).unwrap();
    (O::PairedSingleWidth(width), O::QuantizationRegister(index))
}

pub(crate) fn quantized_offsets(full: bool) {
    // The update form requires a nonzero GPR. Its number may equal the
    // FPR number. The 12-bit displacement is signed independently of W:I.
    let edges = [-2048, -1025, -1, 0, 1, 1024, 2047];
    for (op, form, update) in [
        (56, I::PsqL, false),
        (57, I::PsqLu, true),
        (60, I::PsqSt, false),
        (61, I::PsqStu, true),
    ] {
        for d in 0..32 {
            for a in 0..32 {
                for wi in 0..16 {
                    let (width, quant) = quantization(wi);
                    let prefix = op << 26 | d << 21 | a << 16 | wi << 12;
                    let verify = |offset| {
                        constrained(
                            prefix | (offset as u32 & 4095),
                            form,
                            [f(d), O::SignedImmediate(offset), g(a), width, quant],
                            !update || a != 0,
                        );
                    };
                    if full {
                        (-2048..=2047).for_each(verify);
                    } else {
                        edges.into_iter().for_each(verify);
                    }
                }
            }
        }
    }
}

fn field(n: u32) -> O {
    O::ConditionRegisterField(p::ConditionRegisterField::new((n / 4) as u8).unwrap())
}

fn bit(n: u32) -> O {
    O::ConditionRegisterBit(p::ConditionRegisterBit::new(n as u8).unwrap())
}

// IBM 750CL Tables A-1, A-8 and B-1, and the individual instructions.
// ps_merge10 has XO=592 on p. 581. frsqrte has XO=26 on p. 427.
// A form: only five bits of the extended opcode. X form: all ten.
fn floating_word(op: u32, d: u32, a: u32, b: u32, tail: u32) {
    let word = op << 26 | d << 21 | a << 16 | b << 11 | tail;
    let rc = tail & 1 != 0;
    let xo = tail / 2;
    let c = xo / 32;
    let record = |form, operands: &[O]| {
        let modifiers = p::InstructionModifiers {
            record: rc,
            ..Default::default()
        };
        both(
            0,
            word,
            Instruction::with_modifiers(form, modifiers, operands).unwrap(),
        );
    };
    if op == 4 && matches!(xo % 64, 6 | 7 | 38 | 39) {
        if rc {
            return reject(word);
        }
        let form = match xo % 64 {
            6 => I::PsqLx,
            7 => I::PsqStx,
            38 => I::PsqLux,
            39 => I::PsqStux,
            _ => unreachable!(),
        };
        let (width, index) = quantization(xo / 64);
        return constrained(
            word,
            form,
            [f(d), g(a), g(b), width, index],
            xo % 64 < 32 || a != 0,
        );
    }
    let fused = |form| record(form, &[f(d), f(a), f(c), f(b)]);
    let three = |form| record(form, &[f(d), f(a), f(b)]);
    let multiply = |form| record(form, &[f(d), f(a), f(c)]);
    let unary = |form| record(form, &[f(d), f(b)]);
    let cmp = |form| record(form, &[field(d), f(a), f(b)]);
    let column = |forms: [I; 3]| {
        forms[match op {
            4 => 0,
            59 => 1,
            63 => 2,
            _ => unreachable!(),
        }]
    };
    match (op, xo % 32) {
        (4, 10) => fused(I::PsSum0),
        (4, 11) => fused(I::PsSum1),
        (4, 12) if b == 0 => multiply(I::PsMuls0),
        (4, 13) if b == 0 => multiply(I::PsMuls1),
        (4, 14) => fused(I::PsMadds0),
        (4, 15) => fused(I::PsMadds1),
        (_, 18) if c == 0 => three(column([I::PsDiv, I::Fdivs, I::Fdiv])),
        (_, 20) if c == 0 => three(column([I::PsSub, I::Fsubs, I::Fsub])),
        (_, 21) if c == 0 => three(column([I::PsAdd, I::Fadds, I::Fadd])),
        (4, 23) => fused(I::PsSel),
        (63, 23) => fused(I::Fsel),
        (4, 24) if a == 0 && c == 0 => unary(I::PsRes),
        (59, 24) if a == 0 && c == 0 => unary(I::Fres),
        (_, 25) if b == 0 => multiply(column([I::PsMul, I::Fmuls, I::Fmul])),
        (4, 26) if a == 0 && c == 0 => unary(I::PsRsqrte),
        (63, 26) if a == 0 && c == 0 => unary(I::Frsqrte),
        (_, 28) => fused(column([I::PsMsub, I::Fmsubs, I::Fmsub])),
        (_, 29) => fused(column([I::PsMadd, I::Fmadds, I::Fmadd])),
        (_, 30) => fused(column([I::PsNmsub, I::Fnmsubs, I::Fnmsub])),
        (_, 31) => fused(column([I::PsNmadd, I::Fnmadds, I::Fnmadd])),
        _ => match (op, xo) {
            (4, 0) if d % 4 == 0 && !rc => cmp(I::PsCmpu0),
            (4, 32) if d % 4 == 0 && !rc => cmp(I::PsCmpo0),
            (4, 64) if d % 4 == 0 && !rc => cmp(I::PsCmpu1),
            (4, 96) if d % 4 == 0 && !rc => cmp(I::PsCmpo1),
            (4, 40) if a == 0 => unary(I::PsNeg),
            (4, 72) if a == 0 => unary(I::PsMr),
            (4, 136) if a == 0 => unary(I::PsNabs),
            (4, 264) if a == 0 => unary(I::PsAbs),
            (4, 528) => three(I::PsMerge00),
            (4, 560) => three(I::PsMerge01),
            (4, 592) => three(I::PsMerge10),
            (4, 624) => three(I::PsMerge11),
            (4, 1014) if d == 0 && !rc => record(I::DcbzL, &[g(a), g(b)]),
            (63, 0) if d % 4 == 0 && !rc => cmp(I::Fcmpu),
            (63, 32) if d % 4 == 0 && !rc => cmp(I::Fcmpo),
            (63, 12) if a == 0 => unary(I::Frsp),
            (63, 14) if a == 0 => unary(I::Fctiw),
            (63, 15) if a == 0 => unary(I::Fctiwz),
            (63, 38) if a == 0 && b == 0 => record(I::Mtfsb1, &[bit(d)]),
            (63, 40) if a == 0 => unary(I::Fneg),
            (63, 64) if d % 4 == 0 && a % 4 == 0 && b == 0 && !rc => {
                record(I::Mcrfs, &[field(d), field(a)])
            }
            (63, 70) if a == 0 && b == 0 => record(I::Mtfsb0, &[bit(d)]),
            (63, 72) if a == 0 => unary(I::Fmr),
            (63, 134) if d % 4 == 0 && a == 0 && b % 2 == 0 => record(
                I::Mtfsfi,
                &[
                    field(d),
                    O::FpscrImmediate(p::FpscrImmediate::new((b / 2) as u8).unwrap()),
                ],
            ),
            (63, 136) if a == 0 => unary(I::Fnabs),
            (63, 264) if a == 0 => unary(I::Fabs),
            (63, 583) if a == 0 && b == 0 => record(I::Mffs, &[f(d)]),
            (63, 711) if d < 16 && a % 2 == 0 => record(
                I::Mtfsf,
                &[
                    O::FpscrFieldMask(p::FpscrFieldMask::new((d * 16 + a / 2) as u8)),
                    f(b),
                ],
            ),
            _ => reject(word),
        },
    }
}

pub(crate) fn floating(full: bool) {
    for op in [4, 59, 63] {
        for d in 0..32 {
            for a in 0..32 {
                for b in 0..32 {
                    if full || ([0, 1, 31].contains(&a) && [0, 17, 30, 31].contains(&b)) {
                        for tail in 0..2048 {
                            floating_word(op, d, a, b, tail);
                        }
                    } else if op == 4 {
                        for wi in 0..16 {
                            for xo in [6, 7, 38, 39] {
                                for rc in 0..=1 {
                                    floating_word(op, d, a, b, wi << 7 | xo << 1 | rc);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[path = "powerpc/primary.rs"]
mod primary;
pub(crate) use primary::primary;

#[path = "powerpc/extended.rs"]
mod extended;
#[path = "powerpc/spr.rs"]
mod spr;
pub(crate) use extended::extended;
