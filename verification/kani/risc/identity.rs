//! Fixed fields and operand identity. Encoding always starts from the
//! independently constructed instruction, including when decoding fails.
#[path = "../../predicates/vr.rs"]
mod vr;
use vr4300::{FloatingFormat, FloatingRegister, Instruction as Vr, StatusFr};

// NEC VR4300 U10504EJ7V0UM00 p. 565 and Fig. 17-3.
// Wire order: COP1 | fmt | ft | fs | 00000 | 11 | cond.
#[kani::proof]
#[kani::unwind(5)]
fn vr_compare() {
    let double: bool = kani::any();
    let fr1: bool = kani::any();
    let fr = if fr1 { StatusFr::One } else { StatusFr::Zero };
    let fs = kani::any::<u8>() & 31;
    let ft = kani::any::<u8>() & 31;
    let zero_slot = kani::any::<u8>() & 31;
    let cond = kani::any::<u8>() & 15;
    let predicate = vr::PREDICATES[usize::from(cond)];
    let expected = Vr::FloatingCompare {
        predicate,
        format: if double {
            FloatingFormat::Double
        } else {
            FloatingFormat::Single
        },
        left: FloatingRegister::new(fs).unwrap(),
        right: FloatingRegister::new(ft).unwrap(),
    };
    let registers_valid = fr1 || (fs % 2 == 0 && ft % 2 == 0);
    let bytes = [0x46, 32 * u8::from(double) + ft, fs * 8, 0x30 + cond];
    let canonical = u32::from_be_bytes(bytes);
    let encoded = vr4300::encode_word(&expected, 0, fr);
    if registers_valid {
        assert_eq!(encoded.unwrap(), canonical);
    } else {
        assert!(matches!(
            encoded,
            Err(vr4300::EncodeError::Fr0OddFloatingRegister { .. })
        ));
    }
    let raw = canonical + 64 * u32::from(zero_slot);
    let decoded = vr4300::decode_word(raw, 0, fr);
    if registers_valid && zero_slot == 0 {
        assert_eq!(decoded.unwrap(), expected);
    } else {
        assert!(matches!(decoded,Err(vr4300::DecodeError::ReservedWord{word}) if word==raw));
    }
}

// EE Core Instruction Set Manual v6, pp. 202, 215, 254. PLZCW names
// rs. The two pixel instructions name rt. No third GPR is encoded.
#[kani::proof]
#[kani::unwind(5)]
fn ee_two_register_encodings() {
    use r5900::{GeneralRegister as G, Instruction, InstructionForm::*, Operands};
    let rd = kani::any::<u8>() & 31;
    let src = kani::any::<u8>() & 31;
    let check = |form, bytes| {
        let expected = Instruction::new(
            form,
            Operands::TwoGeneral {
                destination: G::new(rd).unwrap(),
                source: G::new(src).unwrap(),
            },
        )
        .unwrap();
        assert_eq!(
            r5900::encode_word(&expected, 0).unwrap().to_le_bytes(),
            bytes
        );
    };
    check(Pext5, [0x88, 8 * rd + 7, src, 0x70]);
    check(Ppac5, [0xc8, 8 * rd + 7, src, 0x70]);
    check(Plzcw, [4, 8 * rd, (src % 8) * 32, 0x70 + src / 8]);
}

// VU User's Manual 6.0 §5.1.3 and pp. 234–235. The direction is
// admissible if permitted in at least one VU0 state. Neither the
// interlock bit nor the chosen GPR can change that permission.
#[kani::proof]
#[kani::unwind(5)]
fn ee_control_transfers() {
    use r5900::{
        GeneralRegister, Instruction,
        InstructionForm::{Cfc2, Ctc2},
        Operands, VectorControlRegister as C, VectorInterlock,
    };
    let t = kani::any::<u8>() & 31;
    let id = kani::any::<u8>() & 31;
    let wait: bool = kani::any();
    let read = matches!(id,0..=18|20|21|22|26..=29);
    let write = matches!(id, 0..=16 | 18 | 20 | 21 | 22 | 27 | 28 | 31);
    let register = C::new(id);
    assert_eq!(register.is_some(), read || write);
    let Some(control) = register else { return };
    let check = |form, permitted, selector: u8| {
        let instruction = Instruction::new(
            form,
            Operands::VectorControlTransfer {
                general: GeneralRegister::new(t).unwrap(),
                control,
                interlock: if wait {
                    VectorInterlock::With
                } else {
                    VectorInterlock::Without
                },
            },
        );
        assert_eq!(instruction.is_ok(), permitted);
        if let Ok(i) = instruction {
            let word = r5900::encode_word(&i, 0).unwrap();
            assert_eq!(
                word.to_le_bytes(),
                [u8::from(wait), id * 8, selector + t, 0x48]
            );
        }
    };
    check(Cfc2, read, 0x40);
    check(Ctc2, write, 0xc0);
}
