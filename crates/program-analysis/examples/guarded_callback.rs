//! Exchange a writable callback pointer, then invoke the current value
//! if nonzero. The handler remains an open interface.

use program_analysis::calls::{
    Callback, Contract, Function, Origin, Permit, WordContract, verify_psx_with_words,
};
use psx_r3000a::{Instruction as I, Location::Gpr, Register as R};

const WORD: u32 = 0x400;
const EXCHANGE: u32 = 0x100;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let load = |rt| I::Lw {
        rt,
        base: R::ZERO,
        offset: WORD as i16,
    };
    let ret = I::Jr { rs: R::RA };
    let exchange = [
        (EXCHANGE, load(R::V0)),
        (0x104, I::nop()),
        (0x108, ret.clone()),
        (
            0x10c,
            I::Sw {
                rt: R::A0,
                base: R::ZERO,
                offset: WORD as i16,
            },
        ),
    ];
    let mut dispatch = [
        (
            0,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: -8,
            },
        ),
        (
            4,
            I::Sw {
                rt: R::RA,
                base: R::SP,
                offset: 4,
            },
        ),
        (8, I::Jal { target: EXCHANGE }),
        (12, I::nop()),
        (16, load(R::T0)),
        (20, I::nop()),
        (
            24,
            I::Beq {
                rs: R::T0,
                rt: R::ZERO,
                target: 40,
            },
        ),
        (28, I::nop()),
        (
            32,
            I::Jalr {
                rs: R::T0,
                rd: R::RA,
            },
        ),
        (
            36,
            I::Addiu {
                rt: R::A0,
                rs: R::ZERO,
                immediate: 7,
            },
        ),
        (
            40,
            I::Lw {
                rt: R::RA,
                base: R::SP,
                offset: 4,
            },
        ),
        (
            44,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: 8,
            },
        ),
        (48, ret),
        (52, I::nop()),
    ];
    let check = |code: &[(u32, I)]| {
        let handler = Callback {
            site: 32,
            word: WORD,
            contract: Contract {
                requires: &[(Gpr(R::A0), 7..=7)],
                ..Default::default()
            },
            preserves: &[],
        };
        let effects = WordContract {
            writes: &[(WORD, Origin::Register(Gpr(R::A0)))],
            returns: &[(Gpr(R::V0), WORD)],
            ..Default::default()
        };
        verify_psx_with_words(
            &[
                Function::new(0, code, Contract::default()).with_callbacks(&[handler]),
                Function::new(EXCHANGE, &exchange, Contract::default()).with_words(effects),
            ],
            8,
            &[],
            &[WORD],
            |s| {
                if s.pc == 0x10c {
                    Permit::Word(WORD)
                } else {
                    Permit::Reject
                }
            },
        )
    };

    let proof = check(&dispatch)?;
    let inputs = proof.inputs(32).unwrap();
    assert_eq!(inputs.word(WORD), Some(Origin::Register(Gpr(R::A0))));
    assert_eq!(inputs.origin(&Gpr(R::A0)), Some(Origin::Constant(7)));
    assert_eq!(proof.graph.calls(0).unwrap()[0].target, EXCHANGE);
    assert_eq!(proof.graph.callbacks(0).unwrap()[0].word, WORD);
    assert_eq!(proof.graph.stack(0).unwrap().bound(), None);
    println!("Checked the exchange and the guarded call. The handler's stack use is unknown.");

    // The slot executes on both arms. It can invalidate the tested pointer.
    dispatch[7].1 = I::Addiu {
        rt: R::T0,
        rs: R::ZERO,
        immediate: 0,
    };
    let error = check(&dispatch).expect_err("overwritten pointer");
    println!("Replacing the tested pointer fails with {error}");
    Ok(())
}

#[test]
fn the_guard_depends_on_the_loaded_value() {
    main().unwrap();
}
