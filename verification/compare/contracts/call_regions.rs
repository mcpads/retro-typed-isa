//! Check the promised input/output relation across JSR, a bypass,
//! a stack copy and a final call with a different slot value.
use super::Rows;
use program_analysis::{
    RegisterValue::Constant,
    calls::{CallProfile, Contract, Function, RegionExit, VerifiedCallees},
};

fn check<S: CallProfile>(
    words: &[u16; 12],
    decode: impl Fn(u16) -> S::Instruction,
    register: S::Location,
    promise: u32,
) -> Vec<u32> {
    let code: Vec<_> = [0, 2, 4, 6, 8, 10, 12, 14, 32, 34, 64, 66]
        .into_iter()
        .zip(words.iter().copied().map(decode))
        .collect();
    let mut contract = Contract::default();
    let keep = [register];
    let give = [(register, Constant(9))];
    match promise {
        0 => (),
        1 => contract.preserves = &keep,
        2 => contract.returns = &give,
        _ => unreachable!(),
    }
    let required = [(register, 3..=3)];
    let final_call = Contract {
        stack_arguments: 4,
        requires: &required,
        ..Default::default()
    };
    let definitions = [
        Function::new(32, &code[8..10], contract),
        Function::new(64, &code[10..], final_call),
    ];
    let Ok(verified) = VerifiedCallees::<S>::verify(&definitions, 4, &[], |_| false) else {
        return vec![0];
    };
    let root = Function::new(0, &code[..8], Contract::default()).with_indirect_calls(&[(6, 32)]);
    let end = RegionExit::Call {
        site: 12,
        resume: 16,
    };
    let Ok(proof) = verified.verify_region(root, end, &[], |_| false) else {
        return vec![0];
    };
    let pushed = proof.operands(10).unwrap().get(&register).constant();
    let inputs = proof.inputs(12).unwrap();
    assert_eq!(inputs.registers().get(&register).constant(), Some(3));
    assert_eq!(inputs.stack_word(0).unwrap().value.constant(), pushed);
    std::iter::once(1).chain(pushed).collect()
}

pub(super) fn compare(rows: &mut Rows) {
    use sh4::{FpscrState, FpuPrecision::Single, FpuTransferSize};
    let mode = FpscrState::new(Single, FpuTransferSize::Single);
    for target in [0, 32, 40] {
        for original in [9, 48] {
            for bypass in [0, 1] {
                for (slot, effect) in [0x0009, 0xe220, 0xe228, 0xe909, 0xe931]
                    .into_iter()
                    .enumerate()
                {
                    for promise in 0..=2 {
                        for write in [0, 1] {
                            let words = [
                                if target == 0 { 0x0009 } else { 0xe200 | target },
                                0xe900 | original,
                                if bypass == 1 { 0x8901 } else { 0x0009 },
                                0x420b,
                                effect,
                                0x2f96,
                                0xb018,
                                0xe903,
                                0x000b,
                                if write == 1 { 0xe909 } else { 0x0009 },
                                0x000b,
                                0x0009,
                            ];
                            let args = [
                                target.into(),
                                original.into(),
                                bypass,
                                slot as u32,
                                promise,
                                write,
                            ];
                            let result = check::<sh2::Sh2>(
                                &words,
                                |w| sh2::decode_word(w).unwrap(),
                                sh2::Location::Register(sh2::Register::R9),
                                promise,
                            );
                            let other = check::<sh4::Sh4Pr0Sz0>(
                                &words,
                                |w| sh4::decode_word(w, mode).unwrap(),
                                sh4::Location::General(sh4::GeneralRegisterLocation::Primary(
                                    sh4::Register::R9,
                                )),
                                promise,
                            );
                            assert_eq!(result, other, "SuperH {args:?}");
                            rows.check("call-region", &args, result);
                        }
                    }
                }
            }
        }
    }
}
