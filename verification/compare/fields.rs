//! Each stream input names the instruction independently of its machine word.
mod rows;
#[path = "../predicates/vr.rs"]
mod vr;
use rows::Rows;

fn matrices(rows: &mut Rows) {
    use allegrex::{
        Instruction, MatrixRegister, VectorSize::*, VfpuForm, VfpuInstruction, VfpuOperands,
        VfpuOperation,
    };
    let matrix = |n: u32| MatrixRegister::new(n.try_into().unwrap()).unwrap();
    for (size, shape, opcode) in [
        (2, Pair, 0xf000_0080),
        (3, Triple, 0xf000_8000),
        (4, Quad, 0xf000_8080),
    ] {
        let form = VfpuForm::new(VfpuOperation::MatrixMultiply, Some(shape)).unwrap();
        for bank in 0..8 {
            let vd = 4 * ((bank + 1) % 8);
            let vt = 4 * ((bank + 2) % 8);
            for line in 0..4 {
                for start in 0..2 {
                    for transposed in 0..2 {
                        let left = matrix(4 * bank + line + 64 * start + 32 * transposed);
                        let typed = Instruction::Vfpu(
                            VfpuInstruction::new(
                                form,
                                VfpuOperands::ThreeMatrices {
                                    destination: matrix(vd),
                                    left,
                                    right: matrix(vt),
                                },
                            )
                            .unwrap(),
                        );
                        let input = [size, bank, line, start, transposed];
                        // YAPSPD p. 48 note 1, with size bits in the literal opcodes above.
                        let vs = (start << 6) | ((1 - transposed) << 5) | (bank << 2) | line;
                        let word = opcode | (vt << 16) | (vs << 8) | vd;
                        rows.check("vmmul", &input, [word]);
                        assert_eq!(allegrex::decode_word(word, 0).unwrap(), typed, "{input:?}");
                        assert_eq!(allegrex::encode_word(&typed, 0).unwrap(), word, "{input:?}");
                    }
                }
            }
        }
    }
}

fn compares(rows: &mut Rows) {
    use vr4300::{FloatingFormat::*, FloatingRegister as F, Instruction, StatusFr::*};
    for (double, format) in [(0, Single), (1, Double)] {
        for fs in 0..32u8 {
            for ft in 0..32u8 {
                for (cond, predicate) in vr::PREDICATES.into_iter().enumerate() {
                    let input = [double, fs.into(), ft.into(), cond as u32];
                    let [word, fr0, fr1]: [u32; 3] =
                        rows.expected("vr-compare", &input).try_into().unwrap();
                    let typed = Instruction::FloatingCompare {
                        predicate,
                        format,
                        left: F::new(fs).unwrap(),
                        right: F::new(ft).unwrap(),
                    };
                    for (fr, valid) in [(Zero, fr0), (One, fr1)] {
                        let decoded = vr4300::decode_word(word, 0, fr);
                        let encoded = vr4300::encode_word(&typed, 0, fr);
                        match valid {
                            1 => {
                                assert_eq!(decoded.unwrap(), typed, "{input:?} {fr:?}");
                                assert_eq!(encoded.unwrap(), word, "{input:?} {fr:?}");
                            }
                            0 => {
                                assert_eq!(
                                    decoded,
                                    Err(vr4300::DecodeError::ReservedWord { word })
                                );
                                assert!(matches!(
                                    encoded,
                                    Err(vr4300::EncodeError::Fr0OddFloatingRegister { .. })
                                ));
                            }
                            _ => panic!("invalid admission bit"),
                        }
                        for fixed in 1..32 {
                            let word = word | fixed << 6;
                            assert_eq!(
                                vr4300::decode_word(word, 0, fr),
                                Err(vr4300::DecodeError::ReservedWord { word })
                            );
                        }
                    }
                }
            }
        }
    }
}

fn registers(rows: &mut Rows) {
    use r5900::{GeneralRegister as G, Instruction, InstructionForm::*, Operands};
    for (id, form, reserved) in [(0, Pext5, 21), (1, Ppac5, 21), (2, Plzcw, 16)] {
        for d in 0..32u8 {
            for s in 0..32u8 {
                let typed = Instruction::new(
                    form,
                    Operands::TwoGeneral {
                        destination: G::new(d).unwrap(),
                        source: G::new(s).unwrap(),
                    },
                )
                .unwrap();
                let input = [id, d.into(), s.into()];
                let [word]: [u32; 1] = rows.expected("ee-registers", &input).try_into().unwrap();
                assert_eq!(r5900::decode_word(word, 0).unwrap(), typed, "{input:?}");
                assert_eq!(r5900::encode_word(&typed, 0).unwrap(), word, "{input:?}");
                for fixed in 1..32 {
                    let word = word | fixed << reserved;
                    assert_eq!(
                        r5900::decode_word(word, 0),
                        Err(r5900::DecodeError::ReservedWord { word })
                    );
                }
            }
        }
    }
}

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    matrices(&mut rows);
    compares(&mut rows);
    registers(&mut rows);
    rows.finish("codec field");
}
