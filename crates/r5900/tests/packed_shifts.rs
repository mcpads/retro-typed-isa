//! EE Core Instruction Set Manual 6.0, pp. 261, 264 and 267.
//! The encoding has a five-bit sa. The explicit undefined-result
//! restriction applies to the two immediate halfword right shifts.
use r5900::{
    AnalysisPoint, Assembler, GeneralRegister as G, Instruction, InstructionForm::*, Operands,
    R5900, ShiftAmount, decode_word, encode_word,
};
use typed_isa_core::StaticSemantics;

#[test]
fn packed_shift_encodings_and_execution_domains() {
    let mut unsound = [0usize; 6];
    for (row, (fun, form)) in [
        (52, Psllh),
        (54, Psrlh),
        (55, Psrah),
        (60, Psllw),
        (62, Psrlw),
        (63, Psraw),
    ]
    .into_iter()
    .enumerate()
    {
        for t in 0..32u32 {
            for d in 0..32u32 {
                for n in 0..32u32 {
                    let word = 28 << 26 | t << 16 | d << 11 | n << 6 | fun;
                    let operands = Operands::ShiftImmediate {
                        destination: G::new(d as u8).unwrap(),
                        source: G::new(t as u8).unwrap(),
                        amount: ShiftAmount::new(n as u8).unwrap(),
                    };
                    let i = Instruction::new(form, operands).unwrap();
                    assert_eq!(encode_word(&i, 0), Ok(word));
                    assert_eq!(decode_word(word, 0).as_ref(), Ok(&i));
                    let defined = !matches!(fun, 54 | 55) || n < 16;
                    let result = R5900::semantics(&i, &AnalysisPoint::new(0));
                    if defined {
                        result.unwrap();
                    } else {
                        unsound[row] += usize::from(result.is_ok());
                    }
                }
            }
        }
    }
    assert_eq!(unsound, [0; 6]);
}

#[test]
fn assembler_checks_the_halfword_right_shift_limit() {
    for fun in [54, 55] {
        for amount in [15, 16, 31] {
            let word = 0x7005_1800 | amount << 6 | fun;
            let mut a = Assembler::new();
            a.emit(decode_word(word, 0).unwrap());
            assert_eq!(a.assemble(0).is_ok(), amount < 16, "{word:08x}");
        }
    }
}
