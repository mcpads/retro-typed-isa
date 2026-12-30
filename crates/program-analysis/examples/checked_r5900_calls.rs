//! Check preservation of a packed register across an external call.
use program_analysis::calls::wide::{Contract, Function, verify_r5900};
use r5900::{GeneralRegister as R, decode_word};

fn main() {
    let root = 0x0010_1000;
    let target = 0x0010_2000;
    let check = |save, restore, upper: &[R]| {
        let code = [
            0x67bd_ffd0, // DADDIU sp,sp,-48
            0xffbf_0028, // SD ra,40(sp)
            0x0c04_0800, // JAL 0x00102000
            save,        // save s0 in the slot
            restore,
            0xdfbf_0028, // LD ra,40(sp)
            0x03e0_0008, // JR ra
            0x67bd_0030, // DADDIU sp,sp,48
        ]
        .into_iter()
        .enumerate()
        .map(|(i, word)| {
            let pc = root + 4 * i as u32;
            (pc, decode_word(word, pc).unwrap())
        })
        .collect::<Vec<_>>();
        let caller = Contract {
            preserves: &[R::S0],
            preserves_upper: upper,
            ..Default::default()
        };
        let external = Contract {
            stack_arguments: 16,
            ..Default::default()
        };
        verify_r5900(
            &[
                Function::new(root, &code, caller),
                Function::external(target, external),
            ],
            16,
        )
    };
    // SQ/LQ s0,16(sp) save both halves clear of the child's first 16 bytes.
    let proof = check(0x7fb0_0010, 0x7bb0_0010, &[R::S0]).unwrap();
    assert_eq!(proof.stack(root).unwrap().checked(), 48);
    assert_eq!(proof.stack(root).unwrap().bound(), None);
    assert_eq!(proof.assumptions().collect::<Vec<_>>(), [target]);
    // SD/LD can satisfy a scalar interface. The child may clobber bits 127..64.
    check(0xffb0_0010, 0xdfb0_0010, &[]).unwrap();
    assert!(check(0xffb0_0010, 0xdfb0_0010, &[R::S0]).is_err());
}
