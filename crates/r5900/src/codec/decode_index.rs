//! All forms fix the primary six bits. Each slice keeps the old order
//! of decreasing mask specificity and then declaration order, including
//! candidates for which an operand check can fail.
use super::{DESCRIPTORS, Descriptor};

struct Index {
    offsets: [u16; 65],
    entries: [u16; DESCRIPTORS.len()],
}

static INDEX: Index = {
    assert!(DESCRIPTORS.len() <= u16::MAX as usize);
    let mut offsets = [0u16; 65];
    let mut entries = [0u16; DESCRIPTORS.len()];
    let mut i = 0;
    while i < DESCRIPTORS.len() {
        let d = DESCRIPTORS[i];
        assert!(d.mask >> 26 == 63 && d.value & !d.mask == 0);
        offsets[(d.value >> 26) as usize + 1] += 1;
        i += 1;
    }
    i = 1;
    while i < offsets.len() {
        offsets[i] += offsets[i - 1];
        i += 1;
    }
    let mut next = offsets;
    let mut bits = 32;
    while bits >= 6 {
        i = 0;
        while i < DESCRIPTORS.len() {
            let d = DESCRIPTORS[i];
            if d.mask.count_ones() == bits {
                let op = (d.value >> 26) as usize;
                entries[next[op] as usize] = i as u16;
                next[op] += 1;
            }
            i += 1;
        }
        bits -= 1;
    }
    Index { offsets, entries }
};

pub(super) fn candidates(word: u32) -> impl Iterator<Item = &'static Descriptor> {
    let op = (word >> 26) as usize;
    let entries =
        &INDEX.entries[usize::from(INDEX.offsets[op])..usize::from(INDEX.offsets[op + 1])];
    entries.iter().map(|&i| &DESCRIPTORS[usize::from(i)])
}

#[test]
fn each_primary_keeps_every_candidate_in_the_original_order() {
    for opcode in 0..64 {
        let mut expected: Vec<_> = DESCRIPTORS
            .iter()
            .filter(|d| d.value >> 26 == opcode)
            .collect();
        expected.sort_by_key(|d| std::cmp::Reverse(d.mask.count_ones()));
        assert!(
            candidates(opcode << 26)
                .map(|d| d.form)
                .eq(expected.iter().map(|d| d.form)),
            "opcode {opcode:02x}"
        );
    }
}
