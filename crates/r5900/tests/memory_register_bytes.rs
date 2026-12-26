//! EE Core v6, SB/SH/SW/SD/SQ and left/right load/store operations.
//! LWR follows the table on p. 83. Loading the sign bit replaces all
//! eight bytes, otherwise bytes 4..8 are preserved.
use r5900::{AnalysisPoint, GeneralRegister, Location, R5900};
use typed_isa_core::{AccessKind, AccessOccurrence as O, StaticSemantics};

fn inputs(word: u32) -> Vec<(u8, u8, O)> {
    let (_, f) = R5900::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0)).unwrap();
    f.location_accesses
        .into_iter()
        .filter_map(|a| match a.location {
            Location::General(g)
                if g.register == GeneralRegister::AT && a.kind == AccessKind::Read =>
            {
                Some((g.byte_offset, g.byte_len, a.occurrence))
            }
            _ => None,
        })
        .collect()
}
#[test]
fn ordinary_stores_use_exactly_the_low_operand_bytes() {
    for (op, n) in [
        (0xa0010000, 1),
        (0xa4010000, 2),
        (0xac010000, 4),
        (0xfc010000, 8),
        (0x7c010000, 16),
    ] {
        assert_eq!(inputs(op), vec![(0, n, O::Always)], "{op:08x}");
    }
}
#[test]
fn only_retained_bytes_are_inputs_to_a_merge_load() {
    for (word, offset, n) in [
        (0x88010001, 0, 2),
        (0x98010001, 3, 5),
        (0x68010003, 0, 4),
        (0x6c010001, 7, 1),
    ] {
        assert_eq!(inputs(word), vec![(offset, n, O::Always)], "{word:08x}");
    }
    assert!(inputs(0x98010000).is_empty());
}
#[test]
fn left_stores_use_the_high_end_of_the_selected_word() {
    for (word, offset, n) in [
        (0xa8010001, 2, 2),
        (0xb8010001, 0, 3),
        (0xb0010003, 4, 4),
        (0xb4010001, 0, 7),
    ] {
        assert_eq!(inputs(word), vec![(offset, n, O::Always)], "{word:08x}");
    }
    for (word, required, other) in [(0xa8810001, 3, 0), (0xb8810001, 0, 1)] {
        let v = inputs(word);
        assert_eq!(v.len(), 2);
        assert!(v.contains(&(required, 1, O::Always)));
        assert!(v.contains(&(other, 3, O::Conditional)));
    }
}
