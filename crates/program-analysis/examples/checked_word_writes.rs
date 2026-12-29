// Return-time preservation and a prohibition on writes are different
// contracts. Check both on a PSX leaf with a restoring return slot.
use program_analysis::calls::{
    Contract, Function, Permit, WordContract, verify_psx_with_words,
    word_writes::{WordWrite, WriteError},
};
use psx_r3000a::decode_word;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const VALUE: u32 = 0x700;
    const OTHER: u32 = 0x704;
    let code = [
        (0x100, 0x8c09_0700), // LW t1,VALUE(zero)
        (0x104, 0xac00_0700), // SW zero,VALUE(zero) in the load delay
        (0x108, 0x03e0_0008), // JR ra
        (0x10c, 0xac09_0700), // SW t1,VALUE(zero) in the return slot
    ]
    .map(|(pc, word)| (pc, decode_word(word, pc).unwrap()));
    let function = Function::new(0x100, &code, Contract::default()).with_words(WordContract {
        preserves: &[VALUE, OTHER],
        ..Default::default()
    });
    let proof = verify_psx_with_words(&[function], 8, &[], &[VALUE, OTHER], |_| {
        Permit::Word(VALUE)
    })?
    .graph;
    let sites = [0x104, 0x10c].map(|site| WordWrite {
        entry: 0x100,
        site,
        address: VALUE,
    });
    proof.verify_word_writes(0x100, &sites)?;
    proof.verify_words_untouched(0x100, &[OTHER])?;
    assert_eq!(
        proof.verify_words_untouched(0x100, &[VALUE]),
        Err(WriteError::Written(sites[0]))
    );
    println!("Both words are preserved. Stores at 0x104 and 0x10c write 0x700.");
    Ok(())
}
