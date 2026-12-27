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
    let equal: bool = kani::any();
    let rs = kani::any::<u8>() & 31;
    let rt = kani::any::<u8>() & 31;
    let word = (if equal { 0x1000_0000 } else { 0x1400_0000 })
        | (u32::from(likely) << 30)
        | (u32::from(rs) << 21)
        | (u32::from(rt) << 16)
        | u32::from(d as u16);
    let base = i128::from(pc) + 4;
    let dest = base + i128::from(d) * 4;
    let op = vr4300::decode_word(word, pc, s);
    if base > i128::from(u64::MAX) || !(0..=i128::from(u64::MAX)).contains(&dest) {
        assert!(matches!(op, Err(vr4300::DecodeError::AddressOverflow {address}) if address == pc));
        return;
    }
    let Ok(
        decoded @ Vr::EqualityBranch {
            condition,
            left,
            right,
            likely: flag,
            target,
        },
    ) = op
    else {
        panic!("expected an equality branch")
    };
    assert_eq!(
        condition,
        if equal {
            EqualityCondition::Equal
        } else {
            EqualityCondition::NotEqual
        }
    );
    assert_eq!(left, R::new(rs).unwrap());
    assert_eq!(right, R::new(rt).unwrap());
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
    ee_target(r5900::InstructionForm::Beq, 4);
    ee_target(r5900::InstructionForm::Bne, 5);
}

#[kani::proof]
#[kani::unwind(48)]
fn ee_likely() {
    ee_target(r5900::InstructionForm::Beql, 20);
    ee_target(r5900::InstructionForm::Bnel, 21);
}

// A concrete form keeps the descriptor lookup independent of the
// register and address fields being verified.
fn ee_target(form: r5900::InstructionForm, opcode: u32) {
    use r5900::{GeneralRegister as G, Instruction, Operands};
    let pc = kani::any::<u32>() & !3;
    let target = kani::any::<u32>();
    let rs = kani::any::<u8>() & 31;
    let rt = kani::any::<u8>() & 31;
    let op = Instruction::new(
        form,
        Operands::BranchTwo {
            left: G::new(rs).unwrap(),
            right: G::new(rt).unwrap(),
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
        let tag = (opcode << 26) | (u32::from(rs) << 21) | (u32::from(rt) << 16);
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
