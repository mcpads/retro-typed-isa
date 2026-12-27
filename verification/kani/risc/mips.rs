//! NEC VR4300 CPU instruction details and EE Core Instruction Set Manual.
//! The slot supplies the base for both relative and region jumps. The VR
//! profile checks address arithmetic and uses all 64 bits. The EE wraps.
use vr4300::{EqualityCondition, GeneralRegister as R, Instruction as Vr, StatusFr};

fn status() -> StatusFr {
    if kani::any() {
        StatusFr::One
    } else {
        StatusFr::Zero
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn vr_branch() {
    let pc = kani::any::<u64>() & !3;
    let s = status();
    let d: i16 = kani::any();
    let likely: bool = kani::any();
    let word = 0x1088_0000 | (u32::from(likely) << 30) | u32::from(d as u16);
    let base = i128::from(pc) + 4;
    let dest = base + i128::from(d) * 4;
    let op = vr4300::decode_word(word, pc, s);
    if base > i128::from(u64::MAX) || !(0..=i128::from(u64::MAX)).contains(&dest) {
        assert!(matches!(op, Err(vr4300::DecodeError::AddressOverflow {address}) if address == pc));
        return;
    }
    let Ok(
        decoded @ Vr::EqualityBranch {
            condition: EqualityCondition::Equal,
            left: R::A0,
            right: R::T0,
            likely: flag,
            target,
        },
    ) = op
    else {
        panic!("expected BEQ or BEQL")
    };
    assert_eq!(flag, likely);
    assert_eq!(i128::from(target), dest);
    assert_eq!(vr4300::encode_word(&decoded, pc, s).unwrap(), word);
}

#[kani::proof]
#[kani::unwind(5)]
fn vr_region() {
    let pc = kani::any::<u64>() & !3;
    let s = status();
    let index = kani::any::<u32>() & 0x03ff_ffff;
    let link: bool = kani::any();
    let word = ((2 + u32::from(link)) << 26) | index;
    let base = u128::from(pc) + 4;
    let op = vr4300::decode_word(word, pc, s);
    if base > u128::from(u64::MAX) {
        assert!(matches!(op, Err(vr4300::DecodeError::AddressOverflow {address}) if address == pc));
        return;
    }
    let Ok(decoded @ Vr::Jump { link: flag, target }) = op else {
        panic!("expected J or JAL")
    };
    assert_eq!(flag, link);
    assert_eq!(
        u128::from(target),
        base / (1 << 28) * (1 << 28) + u128::from(index) * 4
    );
    assert_eq!(vr4300::encode_word(&decoded, pc, s).unwrap(), word);
}

#[kani::proof]
#[kani::unwind(48)]
fn ee_branch() {
    use r5900::{GeneralRegister as G, Instruction, InstructionForm as F, Operands};
    let pc = kani::any::<u32>() & !3;
    let target = kani::any::<u32>();
    let likely: bool = kani::any();
    let op = Instruction::new(
        if likely { F::Beql } else { F::Beq },
        Operands::BranchTwo {
            left: G::A0,
            right: G::T0,
            target,
        },
    )
    .unwrap();
    let delta = i64::from(target) - i64::from(pc) - 4;
    let signed = (delta + (1 << 31)).rem_euclid(1 << 32) - (1 << 31);
    let valid = signed % 4 == 0 && (-131_072..=131_068).contains(&signed);
    let encoded = r5900::encode_word(&op, pc);
    assert_eq!(encoded.is_ok(), valid);
    if let Ok(word) = encoded {
        let tag = if likely { 0x5088_0000 } else { 0x1088_0000 };
        assert_eq!(word, tag | u32::from((signed / 4) as u16));
    }
}

#[kani::proof]
#[kani::unwind(48)]
fn ee_region() {
    use r5900::{Instruction, InstructionForm as F, Operands};
    let pc = kani::any::<u32>() & !3;
    let target = kani::any::<u32>();
    let link: bool = kani::any();
    let op = Instruction::new(if link { F::Jal } else { F::J }, Operands::Jump { target }).unwrap();
    let region = ((u64::from(pc) + 4) / (1 << 28)) % 16;
    let encoded = r5900::encode_word(&op, pc);
    assert_eq!(
        encoded.is_ok(),
        target % 4 == 0 && u64::from(target) / (1 << 28) == region
    );
    if let Ok(word) = encoded {
        let index = (target / 4) % (1 << 26);
        assert_eq!(word, ((2 + u32::from(link)) << 26) | index);
    }
}
