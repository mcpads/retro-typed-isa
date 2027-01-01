// Check a placed SH-2 caller through its second JSR. The first slot
// pushes R9. At the second call R9 changes after the second push.
use program_analysis::calls::{Contract, Function, Origin, RegionExit, VerifiedCallees};
use sh2::{Location::Register, Register as R, Sh2};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut image = [0u8; 68];
    image[..16].copy_from_slice(&[
        0xe9, 0x30, // MOV #48,R9
        0xd0, 0x07, // MOV.L @(28,PC),R0
        0x40, 0x0b, // JSR @R0
        0x2f, 0x96, // MOV.L R9,@-R15
        0x2f, 0x96, // MOV.L R9,@-R15
        0xd0, 0x05, // MOV.L @(20,PC),R0
        0x40, 0x0b, // JSR @R0
        0xe9, 0x01, // MOV #1,R9
    ]);
    image[32..36].copy_from_slice(&64u32.to_be_bytes());
    image[64..].copy_from_slice(&[0, 11, 0, 9]); // RTS, NOP
    let code = |start: usize, end: usize| {
        (start..end)
            .step_by(2)
            .map(|i| {
                let word = u16::from_be_bytes([image[i], image[i + 1]]);
                (i as u32, sh2::decode_word(word).unwrap())
            })
            .collect::<Vec<_>>()
    };

    let callee = code(64, 68);
    let keep = [Register(R::R9)];
    let contract = Contract {
        preserves: &keep,
        stack_arguments: 4,
        ..Default::default()
    };
    let checked =
        VerifiedCallees::<Sh2>::verify(&[Function::new(64, &callee, contract)], 4, &[], |_| false)?;

    let caller = code(0, 16);
    let root =
        Function::new(0, &caller, Contract::default()).with_indirect_calls(&[(4, 64), (12, 64)]);
    let proof = checked.verify_installed_region(
        root,
        RegionExit::Call {
            site: 12,
            resume: 16,
        },
        &[(32, 64u32.to_be_bytes())],
        |_| false,
        &image,
        |pc| Some(pc as usize),
    )?;
    assert_eq!(
        proof.operands(8).unwrap().get(&Register(R::R9)).constant(),
        Some(48)
    );
    let args = proof.inputs(12).unwrap();
    assert_eq!(args.origin(&Register(R::R9)), Some(Origin::Constant(1)));
    assert_eq!(
        args.stack_word(0).unwrap().origin,
        Some(Origin::Constant(48))
    );
    assert_eq!(args.stack_word(4), None);
    // Establish eight available bytes below the aligned entry SP, no
    // aliases and immutable code and data before using these facts.
    assert_eq!(proof.graph.stack(0).unwrap().bound(), Some(8));
    Ok(())
}
