//! MIPS JALR reads rs before the slot. Both links are PC + 8.
//! A load in the final slot still has a pending result on R3000A.
use program_analysis::{
    ReadyError,
    RegisterValue::Constant,
    calls::{CallProfile, Contract, Error, Function, RegionExit::Call, VerifiedCallees},
};
use typed_isa_core::PathError;

fn check<S: CallProfile>(
    decode: impl Fn(u32, u32) -> S::Instruction,
    saved: S::Location,
    delayed: bool,
) where
    S::SemanticError: std::fmt::Debug,
{
    let code = |entry, words: &[u32]| {
        words
            .iter()
            .enumerate()
            .map(|(i, &word)| {
                let pc = entry + 4 * i as u32;
                (pc, decode(word, pc))
            })
            .collect::<Vec<_>>()
    };
    let leaf = code(0x2000, &[0x03e0_0008, 0]);
    let sink = code(0x3000, &[0x03e0_0008, 0]);
    let keep = [saved];
    let a = Contract {
        preserves: &keep,
        ..Default::default()
    };
    let b = Contract {
        stack_arguments: 16,
        ..Default::default()
    };
    let verified = VerifiedCallees::<S>::verify(
        &[
            Function::new(0x2000, &leaf, a),
            Function::new(0x3000, &sink, b),
        ],
        16,
        &[],
        |_| false,
    )
    .unwrap();
    let root = |slot| {
        let ops = code(
            0x1000,
            &[
                0x2410_0030, // addiu s0,zero,48
                0x2408_2000, // addiu t0,zero,0x2000
                0x0100_f809, // jalr ra,t0
                0x2410_0031, // addiu s0,zero,49
                0x27bd_fff0, // addiu sp,sp,-16
                0x0c00_0c00, // jal 0x3000
                slot,
            ],
        );
        verified.verify_region(
            Function::new(0x1000, &ops, Contract::default())
                .with_indirect_calls(&[(0x1008, 0x2000)]),
            Call {
                site: 0x1014,
                resume: 0x101c,
            },
            &[],
            |_| false,
        )
    };
    let proof = root(0xafb0_0000).unwrap(); // sw s0,0(sp)
    assert_eq!(
        proof.inputs(0x1008).unwrap().registers().get(&saved),
        Constant(49)
    );
    assert_eq!(
        proof.inputs(0x1014).unwrap().stack_word(0).unwrap().value,
        Constant(49)
    );
    assert_eq!(proof.graph.stack(0x1000).unwrap().bound(), Some(16));
    let loaded = root(0x8c08_0000); // lw t0,0(zero)
    if delayed {
        assert!(matches!(
            loaded,
            Err(Error::Path {
                source: PathError::Rejected(6, ReadyError::PendingBoundary(_)),
                ..
            })
        ));
    } else {
        loaded.unwrap();
    }
}

#[test]
fn target_and_inputs_cross_only_ready_edges() {
    check::<allegrex::Allegrex>(
        |w, pc| allegrex::decode_word(w, pc).unwrap(),
        allegrex::Location::GeneralRegister(allegrex::GeneralRegister::S0),
        false,
    );
    check::<psx_r3000a::PsxR3000A>(
        |w, pc| psx_r3000a::decode_word(w, pc).unwrap(),
        psx_r3000a::Location::Gpr(psx_r3000a::Register::S0),
        true,
    );
}
