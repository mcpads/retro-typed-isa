//! The call slot pushes a register after the first push and before
//! the callee sees SP. Check the same boundary on both SuperH CPUs.
use super::Rows;
use program_analysis::calls::{
    Contract, Function, Origin, Permit, WordProof, verify_sh2_with_words, verify_sh4_with_words,
};

fn observe<L: Copy + Eq>(proof: &WordProof<L>, off: u32) -> Vec<u32> {
    let input = proof.inputs(8).unwrap();
    let Some(word) = input.stack_word(off) else {
        return vec![0];
    };
    match word.value.constant() {
        Some(n) if word.origin == Some(Origin::Constant(n)) => vec![1, n],
        _ => vec![1],
    }
}

pub(super) fn compare(rows: &mut Rows) {
    use sh4::{FpscrState, FpuPrecision, FpuTransferSize};
    let mode = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
    for older in [0u16, 17, 127] {
        for newer in [0u16, 61] {
            let words = [
                0x4f22,
                0xe100 | older,
                0x2f16,
                0xe200 | newer,
                0xb00a,
                0x2f26,
                0x7f08,
                0x4f26,
                0x000b,
                0x0009,
                0x000b,
                0x0009,
            ];
            let code = words
                .into_iter()
                .zip([0, 2, 4, 6, 8, 10, 12, 14, 16, 18, 32, 34]);
            let a: Vec<_> = code
                .clone()
                .map(|(w, p)| (p, sh2::decode_word(w).unwrap()))
                .collect();
            let b: Vec<_> = code
                .map(|(w, p)| (p, sh4::decode_word(w, mode).unwrap()))
                .collect();
            for count in [0, 4, 8] {
                let first = verify_sh2_with_words(
                    &[
                        Function::new(0, &a[..10], Contract::default()),
                        Function::new(
                            32,
                            &a[10..],
                            Contract {
                                stack_arguments: count,
                                ..Default::default()
                            },
                        ),
                    ],
                    4,
                    &[],
                    &[],
                    |_| Permit::Reject,
                )
                .unwrap();
                let second = verify_sh4_with_words(
                    &[
                        Function::new(0, &b[..10], Contract::default()),
                        Function::new(
                            32,
                            &b[10..],
                            Contract {
                                stack_arguments: count,
                                ..Default::default()
                            },
                        ),
                    ],
                    mode,
                    4,
                    &[],
                    &[],
                    |_| Permit::Reject,
                )
                .unwrap();
                for off in [0, 1, 3, 4, 5, 8, u32::MAX - 3, u32::MAX] {
                    let inputs = [u32::from(older), u32::from(newer), count, off];
                    let actual = observe(&first, off);
                    assert_eq!(observe(&second, off), actual, "SuperH {inputs:?}");
                    rows.check("call-argument", &inputs, actual);
                }
            }
        }
    }
}
