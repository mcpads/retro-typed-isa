//! EE Core Instruction Set Manual 6.0, PEXT5 (202), PLZCW (215),
//! PPAC5 (254). A fixed zero field is not a third register operand.
use r5900::{
    AnalysisPoint, DecodeError, GeneralRegister as G, Instruction, InstructionForm::*, Location,
    Operands, R5900, decode_word, encode_word,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

const PC: u32 = 0x0010_0000;
fn g(index: u8) -> G {
    G::new(index).unwrap()
}

#[test]
fn pixel_conversions_use_rt_and_fix_rs_to_zero() {
    for (word, form) in [(0x7003_4788, Pext5), (0x7003_47c8, Ppac5)] {
        let expected = Instruction::new(
            form,
            Operands::TwoGeneral {
                destination: g(8),
                source: g(3),
            },
        )
        .unwrap();
        assert_eq!(encode_word(&expected, PC).unwrap(), word);
        assert_eq!(decode_word(word, PC).unwrap(), expected);
        for left in [g(0), g(5)] {
            assert!(
                Instruction::new(
                    form,
                    Operands::ThreeGeneral {
                        destination: g(8),
                        left,
                        right: g(3)
                    }
                )
                .is_err()
            );
        }
    }
}

#[test]
fn plzcw_uses_rs_and_fixes_rt_to_zero() {
    let expected = Instruction::new(
        Plzcw,
        Operands::TwoGeneral {
            destination: g(8),
            source: g(5),
        },
    )
    .unwrap();
    assert_eq!(encode_word(&expected, PC).unwrap(), 0x70a0_4004);
    assert_eq!(decode_word(0x70a0_4004, PC).unwrap(), expected);
}

#[test]
fn fixed_fields_reject_all_nonzero_indices() {
    for (word, shift) in [(0x7003_4788, 21), (0x7003_47c8, 21), (0x70a0_4004, 16)] {
        for n in 1..32u32 {
            let bad = word | n << shift;
            assert!(
                matches!(decode_word(bad,PC),Err(DecodeError::ReservedWord{word}) if word==bad),
                "{bad:08x}"
            );
        }
    }
}

#[test]
fn source_and_destination_cover_only_the_documented_register_bytes() {
    for (word, source, width) in [
        (0x7003_4788u32, 3, 16),
        (0x7003_47c8, 3, 16),
        (0x70a0_4004, 5, 8),
    ] {
        let (_, facts) =
            R5900::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(PC)).unwrap();
        let accesses: Vec<_> = facts
            .location_accesses
            .into_iter()
            .filter_map(|a| match a.location {
                Location::General(r) => {
                    Some((a.kind, r.register, r.byte_offset, r.byte_len, a.occurrence))
                }
                _ => None,
            })
            .collect();
        // PEXT5 (p. 202) expands the bottom halfword of each word.
        // PPAC5 (p. 254) needs bits in every source byte, including bit 31.
        let mut expected = if word == 0x7003_4788 {
            [0, 4, 8, 12]
                .map(|offset| (Read, g(source), offset, 2, Always))
                .to_vec()
        } else {
            vec![(Read, g(source), 0, width, Always)]
        };
        expected.push((Write, g(8), 0, width, Always));
        assert_eq!(accesses, expected, "{word:08x}");
    }
}
