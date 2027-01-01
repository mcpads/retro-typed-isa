use super::{Rows, project};
use tlcs900h::{AnalysisPoint, Location as L, Tlcs900H};
use typed_isa_core::StaticSemantics;

pub(super) fn compare(rows: &mut Rows) {
    let at = AnalysisPoint::with_current_bank(0x18000, 3);
    let mut observe = |bytes: &[u8]| {
        let (d, f) = Tlcs900H::decode_with_semantics(bytes, &at).unwrap();
        assert_eq!(d.source().as_slice(), bytes);
        let key = bytes.iter().copied().map(u32::from).collect::<Vec<_>>();
        rows.check(
            "tlcs-flags",
            &key,
            project(&f.location_accesses, |l| {
                Some(match l {
                    L::CarryFlag => 0,
                    L::SubtractFlag => 1,
                    L::ParityOverflowFlag => 2,
                    L::HalfCarryFlag => 4,
                    L::ZeroFlag => 6,
                    L::SignFlag => 7,
                    L::AlternateFlags => 8,
                    L::Flags => 9,
                    L::Status => 10,
                    _ => return None,
                })
            }),
        );
    };
    for b in [0x10, 0x11, 0x12, 0x13, 0x16, 0x18, 0x19] {
        observe(&[b]);
    }
    for b in [
        [0xcb, 6],
        [0xcb, 7],
        [0xcb, 0x10],
        [0xdb, 0x0e],
        [0xdb, 0x0f],
        [0xcb, 0x51],
        [0xcb, 0x59],
        [0xdb, 0x19],
    ] {
        observe(&b);
    }
    for op in [0x60, 0x68] {
        for prefix in [0xcb, 0xdb, 0x93] {
            observe(&[prefix, op]);
        }
    }
    for op in [6, 7] {
        observe(&[0x83, op]);
    }
    for op in [0x33, 0x34] {
        observe(&[0xcb, op, 5]);
    }
    for op in 0x28..=0x2c {
        observe(&[0xdb, op]);
    }
    for prefix in [0xcb, 0xc9, 0xb2] {
        observe(&[prefix, 0x2c]);
    }
    observe(&[0xcb, 0x24, 7]);
    observe(&[0xcb, 0x24, 8]);
    for prefix in [0x83, 0x95] {
        for op in 0x10..=0x17 {
            observe(&[prefix, op]);
        }
    }
    for cc in 0..16 {
        observe(&[0x60 | cc, 0]);
        observe(&[0xcb, 0x70 | cc]);
        for op in [0xd0, 0xe0, 0xf0] {
            observe(&[0xb0, op | cc]);
        }
    }
}
