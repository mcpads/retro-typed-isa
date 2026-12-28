//! VU User's Manual 6.0 §5.1.3, p. 201 (directions), pp. 234–235
//! (CFC2 and CTC2). Use the union of stopped and running permissions.
use r5900::{
    GeneralRegister, Instruction, InstructionForm, Operands, VectorControlRegister,
    VectorInterlock, decode_word, encode_word,
};

#[test]
fn vu_control_transfers_admit_only_defined_directions() {
    let (mut accepted, mut decoded, mut constructed, mut encoded) = (0, 0, 0, 0);
    for (op, form, write) in [
        (0x4840_0000, InstructionForm::Cfc2, false),
        (0x48c0_0000, InstructionForm::Ctc2, true),
    ] {
        for id in 0..32u8 {
            let supported = match id {
                0..=16 | 18 | 20..=22 | 27 | 28 => true,
                17 | 26 | 29 => !write,
                31 => write,
                _ => false,
            };
            let control = VectorControlRegister::new(id);
            assert_eq!(control.is_some(), !matches!(id, 19 | 23..=25 | 30));
            for t in 0..32u8 {
                for (i, interlock) in [(0, VectorInterlock::Without), (1, VectorInterlock::With)] {
                    let word = op | u32::from(t) << 16 | u32::from(id) << 11 | i;
                    let raw = decode_word(word, 0);
                    let instruction = control.and_then(|control| {
                        Instruction::new(
                            form,
                            Operands::VectorControlTransfer {
                                general: GeneralRegister::new(t).unwrap(),
                                control,
                                interlock,
                            },
                        )
                        .ok()
                    });
                    if supported {
                        let expected = instruction.unwrap();
                        assert_eq!(raw.unwrap(), expected, "{word:08x}");
                        assert_eq!(encode_word(&expected, 0).unwrap(), word);
                        accepted += 1;
                    } else {
                        decoded += usize::from(raw.is_ok());
                        constructed += usize::from(instruction.is_some());
                        encoded += usize::from(
                            instruction.is_some_and(|ins| encode_word(&ins, 0) == Ok(word)),
                        );
                    }
                }
            }
        }
    }
    // 26 readable, 24 writable. Includes every GPR and both interlocks.
    assert_eq!(accepted, 50 * 32 * 2);
    assert_eq!((decoded, constructed, encoded), (0, 0, 0));
}
