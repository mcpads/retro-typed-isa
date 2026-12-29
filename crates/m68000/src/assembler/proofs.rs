//! M68000PRM Bcc, BRA and BSR. The valid target intervals are relative
//! to the opcode address. The byte extension selector must be excluded.
use super::layout::{adjusted, byte_displacement, window, word_displacement};

#[kani::proof]
fn symbolic_branch_ranges() {
    let source: u32 = kani::any();
    let target: u32 = kani::any();
    let pc = i64::from(source);
    let dest = i64::from(target);
    let byte = byte_displacement(source, target);
    let word = word_displacement(source, target);
    assert_eq!(
        byte.is_some(),
        dest >= pc - 126 && dest <= pc + 129 && dest != pc + 2
    );
    assert_eq!(word.is_some(), dest >= pc - 32766 && dest <= pc + 32769);
    if let Some(short) = byte {
        assert_eq!(pc + 2 + i64::from(short), dest);
    }
    if let Some(long) = word {
        assert_eq!(pc + 2 + i64::from(long), dest);
    }
}

#[kani::proof]
fn crossing_relaxation() {
    let source: u32 = kani::any();
    let target: u32 = kani::any();
    let at: u32 = kani::any();
    // Earlier length increases move the endpoints by monotone prefix
    // sums. Quantify over both sums, even allowing non-word increases.
    let before_source = i64::from(kani::any::<u32>());
    let before_target = i64::from(kani::any::<u32>());
    kani::assume(source < target || before_source >= before_target);
    kani::assume(source > target || before_source <= before_target);
    let original = i64::from(target) - i64::from(source) - 2;
    kani::assume((-128..=127).contains(&original) && original != 0);
    kani::assume(source % 2 == 0 && target % 2 == 0);
    let from = i64::from(source) + before_source;
    let to = i64::from(target) + before_target;
    let old = to - (from + 2);
    kani::assume((-128..=127).contains(&old));

    // Recompute both locations independently after a word is inserted.
    let new_source = from + if at < source { 2 } else { 0 };
    let new_target = to + if at < target { 2 } else { 0 };
    let distance = new_target - (new_source + 2);
    let next = adjusted(source, target, old as i8, at);
    assert!(distance == old || window(at).contains(&source));
    assert_eq!(
        next.is_some(),
        (-128..=127).contains(&distance) && distance != 0
    );
    if let Some(field) = next {
        assert_eq!(new_source + 2 + i64::from(field), new_target);
    }
}
