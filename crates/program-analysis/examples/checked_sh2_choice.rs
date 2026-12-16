use program_analysis::dispatch::{Sh2ChoiceError, Sh2LongwordChoice};
use sh2::{Instruction as I, Register as R};

fn main() -> Result<(), Sh2ChoiceError> {
    // One candidate starts with the longword we want to check.
    let mut code = [
        (0, I::MovLPcRel { disp: 3, rn: R::R4 }),
        (
            2,
            I::MovLLoad {
                rm: R::R4,
                rn: R::R5,
            },
        ),
        (4, I::MovLPcRel { disp: 3, rn: R::R6 }),
        (
            6,
            I::CmpEq {
                rm: R::R5,
                rn: R::R6,
            },
        ),
        (8, I::Bt { disp: 0 }),
        (10, I::MovLPcRel { disp: 3, rn: R::R4 }),
        (12, I::Jmp { rm: R::R4 }),
        (14, I::Nop),
    ];
    let pool = [
        (16, 0x1000u32.to_be_bytes()),
        (20, [0x12, 0x34, 0x56, 0x78]),
        (24, 0x1800u32.to_be_bytes()),
    ];
    let expected = Sh2LongwordChoice {
        probe: 0x1000,
        key: 0x1234_5678,
        equal: 0x1000,
        different: 0x1800,
    };
    expected.verify(&code, &pool)?;
    code[4].1 = I::Bf { disp: 0 };
    assert!(matches!(
        expected.verify(&code, &pool),
        Err(Sh2ChoiceError::Mapping { .. })
    ));
    Ok(())
}
