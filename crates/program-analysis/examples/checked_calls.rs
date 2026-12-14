//! A caller lends 16 bytes to a callee. The callee returns an index in
//! 0..=7. The caller scales it and restores both its saved link and S0.

use program_analysis::{
    RegisterValue::UnsignedRange,
    calls::{Contract, Function, verify_psx},
};
use psx_r3000a::{Instruction as I, Location::Gpr, Register as R};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut caller = [
        (
            0,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: -24,
            },
        ),
        (
            4,
            I::Sw {
                rt: R::RA,
                base: R::SP,
                offset: 20,
            },
        ),
        (
            8,
            I::Sw {
                rt: R::S0,
                base: R::SP,
                offset: 16,
            },
        ),
        (12, I::Jal { target: 0x100 }),
        (
            16,
            I::Andi {
                rt: R::A0,
                rs: R::S0,
                immediate: 15,
            },
        ),
        (
            20,
            I::Lw {
                rt: R::RA,
                base: R::SP,
                offset: 20,
            },
        ),
        (
            24,
            I::Lw {
                rt: R::S0,
                base: R::SP,
                offset: 16,
            },
        ),
        (
            28,
            I::Sll {
                rd: R::V0,
                rt: R::V0,
                shift: 2,
            },
        ),
        (32, I::Jr { rs: R::RA }),
        (
            36,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: 24,
            },
        ),
    ];
    let callee = [
        (
            0x100,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: -8,
            },
        ),
        (
            0x104,
            I::Srl {
                rd: R::V0,
                rt: R::A0,
                shift: 1,
            },
        ),
        (0x108, I::Jr { rs: R::RA }),
        (
            0x10c,
            I::Addiu {
                rt: R::SP,
                rs: R::SP,
                immediate: 8,
            },
        ),
    ];
    let check = |body: &[(u32, I)]| {
        let outer = Contract {
            preserves: &[Gpr(R::S0)],
            returns: &[(Gpr(R::V0), UnsignedRange { min: 0, max: 28 })],
            ..Contract::default()
        };
        let inner = Contract {
            stack_arguments: 16,
            requires: &[(Gpr(R::A0), 0..=15)],
            returns: &[(Gpr(R::V0), UnsignedRange { min: 0, max: 7 })],
            ..Contract::default()
        };
        verify_psx(
            &[
                Function::new(0, body, outer),
                Function::new(0x100, &callee, inner),
            ],
            8,
            |_| false,
        )
    };
    let proof = check(&caller)?;
    assert_eq!(proof.stack(0).unwrap().bound(), Some(32));
    println!("The return value is in 0..=28. Nested frames need 32 bytes.");

    // A matching save and load in the callee's writable area prove nothing.
    caller[1].1 = I::Sw {
        rt: R::RA,
        base: R::SP,
        offset: 12,
    };
    caller[5].1 = I::Lw {
        rt: R::RA,
        base: R::SP,
        offset: 12,
    };
    let error = check(&caller).expect_err("outgoing arguments can overwrite the link");
    println!("Moving the link into the argument area fails: {error}");
    Ok(())
}
