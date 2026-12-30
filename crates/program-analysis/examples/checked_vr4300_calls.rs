//! Prove an indirect call and a result returned through two slots.
use program_analysis::calls::wide::{Contract, Function, Output, verify_vr4300};
use vr4300::{GeneralRegister as R, StatusFr, decode_word};

fn main() {
    let root = 0xffff_ffff_8000_1000;
    let child = 0xffff_ffff_8000_2000;
    let fr = StatusFr::One;
    let code = |base, words: &[u32]| {
        words
            .iter()
            .enumerate()
            .map(|(i, &word)| {
                let pc = base + 4 * i as u64;
                (pc, decode_word(word, pc, fr).unwrap())
            })
            .collect::<Vec<_>>()
    };
    let caller = code(
        root,
        &[
            0x67bd_fff0, // DADDIU sp,sp,-16
            0xffbf_0008, // SD ra,8(sp)
            0x0320_f809, // JALR t9
            0x3404_0007, // ORI a0,zero,7
            0xdfbf_0008, // LD ra,8(sp)
            0x03e0_0008, // JR ra
            0x67bd_0010, // DADDIU sp,sp,16
        ],
    );
    let leaf = code(
        child,
        &[
            0x67bd_ffe0, // DADDIU sp,sp,-32
            0x67bd_0020, // DADDIU sp,sp,32
            0x03e0_0008, // JR ra
            0x0080_1025, // OR v0,a0,zero
        ],
    );
    let caller_contract = Contract {
        requires: &[(R::T9, child..=child)],
        returns: &[(R::V0, Output::Range(7..=7))],
        ..Default::default()
    };
    let verify = |target| {
        let callee_contract = Contract {
            requires: &[(R::A0, 1..=9)],
            returns: &[(R::V0, Output::Entry(R::A0))],
            ..Default::default()
        };
        verify_vr4300(
            &[
                Function::new(root, &caller, caller_contract)
                    .with_indirect_calls(&[(root + 8, target)]),
                Function::new(child, &leaf, callee_contract),
                Function::external(0x8000_2000, Contract::default()),
            ],
            16,
            fr,
        )
    };
    let proof = verify(child).unwrap();
    assert_eq!(proof.stack(root).unwrap().bound(), Some(48));
    assert_eq!(
        proof.reachable(root).unwrap().collect::<Vec<_>>(),
        [root, child]
    );
    // A declaration with only the matching low word cannot change the sampled address.
    assert!(verify(0x8000_2000).is_err());
}
