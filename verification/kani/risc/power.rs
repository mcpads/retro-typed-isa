//! IBM I-form and B-form. The AA bit selects zero or the address of this
//! instruction as the base. The LK bit is independent of representability.
use powerpc_gekko_750cl::{
    BranchOptions, ConditionRegisterBit, Instruction, InstructionForm as F, InstructionModifiers,
    Operand as O, encode_750cl_word, encode_gekko_word,
};

fn lower(conditional: bool) {
    let pc = kani::any::<u32>() & !3;
    let target: u32 = kani::any();
    let absolute: bool = kani::any();
    let link: bool = kani::any();
    let bo = kani::any::<u8>() & 31;
    let bi = kani::any::<u8>() & 31;
    let flags = InstructionModifiers {
        link,
        absolute,
        ..Default::default()
    };
    let address = O::BranchTarget(target);
    let op = if conditional {
        Instruction::with_modifiers(
            F::Bc,
            flags,
            [
                O::BranchOptions(BranchOptions::new(bo).unwrap()),
                O::ConditionRegisterBit(ConditionRegisterBit::new(bi).unwrap()),
                address,
            ],
        )
    } else {
        Instruction::with_modifiers(F::B, flags, [address])
    }
    .unwrap();

    let base = if absolute { 0 } else { pc };
    let difference = i64::from(target) - i64::from(base);
    let limit = if conditional { 1 << 15 } else { 1 << 25 };
    let fits = |d: i64| (-limit..limit).contains(&d);
    let valid = target % 4 == 0
        && (fits(difference) || fits(difference + (1 << 32)) || fits(difference - (1 << 32)));
    let a = encode_gekko_word(&op, pc);
    let b = encode_750cl_word(&op, pc);
    assert_eq!(a.is_ok(), valid);
    assert_eq!(b.is_ok(), valid);
    if valid {
        let prefix = if conditional {
            0x4000_0000 | (u32::from(bo) << 21) | (u32::from(bi) << 16)
        } else {
            0x4800_0000
        };
        let field = difference.rem_euclid(2 * limit) as u32;
        let word = prefix | field | (u32::from(absolute) << 1) | u32::from(link);
        assert_eq!(a.unwrap(), word);
        assert_eq!(b.unwrap(), word);
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn i_form() {
    lower(false);
}

#[kani::proof]
#[kani::unwind(6)]
fn b_form() {
    lower(true);
}
