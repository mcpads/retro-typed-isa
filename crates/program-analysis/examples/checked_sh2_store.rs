use program_analysis::writes::{Sh2WordAddress, Sh2WordError, Sh2WordOp, Sh2WordStore};
use sh2::{Instruction as I, Register as R};

fn main() -> Result<(), Sh2WordError> {
    // Store (input * scale + offset) & 255 through the output pointer.
    let mut code = [
        (
            0,
            I::MovWLoad {
                rm: R::R4,
                rn: R::R1,
            },
        ),
        (
            2,
            I::MulU {
                rm: R::R5,
                rn: R::R1,
            },
        ),
        (4, I::StsMacl { rn: R::R2 }),
        (
            6,
            I::Add {
                rm: R::R6,
                rn: R::R2,
            },
        ),
        (8, I::MovWPcRel { disp: 4, rn: R::R1 }),
        (
            10,
            I::And {
                rm: R::R1,
                rn: R::R2,
            },
        ),
        (
            12,
            I::MovWStore {
                rm: R::R2,
                rn: R::R7,
            },
        ),
    ];
    let pool = [(20, [0, 255])];
    let expected = Sh2WordStore {
        source: R::R4,
        operations: &[
            Sh2WordOp::MultiplyUnsigned(R::R5),
            Sh2WordOp::Add(R::R6),
            Sh2WordOp::Mask {
                address: 20,
                bits: 255,
            },
        ],
        destination: Sh2WordAddress::Register(R::R7),
        branch: None,
    };
    expected.verify(&code, &pool)?;
    // A valid store to the right address can still use the wrong value.
    code[6].1 = I::MovWStore {
        rm: R::R1,
        rn: R::R7,
    };
    assert_eq!(expected.verify(&code, &pool), Err(Sh2WordError::Store(12)));
    Ok(())
}
