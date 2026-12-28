//! Toshiba CPU900H-42–46, 57–58, 100, 119–130 and 148–151.
//! Compare implicit stack traffic with independently encoded LD
//! instructions using r32 = XSP (R=7, extended beginning at FC).
use super::*;
use tlcs900h::{AnalysisPoint as At, Location as L, Tlcs900H};
use typed_isa_core::AccessOccurrence::{Always, Conditional};

fn points() -> impl Iterator<Item = At> {
    std::iter::once(At::new(0xfffffe)).chain((0..4).map(|b| At::with_current_bank(0xfffffe, b)))
}

fn memory(at: At, raw: &[u8], kind: typed_isa_core::AccessKind, len: i32, guarded: bool) -> L {
    let f = Tlcs900H::decode_with_semantics(raw, &at).unwrap().1;
    let mut matches = f
        .location_accesses
        .into_iter()
        .filter(|a| a.kind == kind && matches!(a.location, L::Memory(_)));
    let a = matches.next().unwrap_or_else(|| panic!("{raw:02x?}"));
    assert!(matches.next().is_none(), "{raw:02x?}");
    assert!(matches!(a.location,L::Memory(m) if i32::from(m.byte_len)==len));
    assert_eq!(a.occurrence, if guarded { Conditional } else { Always });
    a.location
}

#[test]
fn implicit_and_explicit_frames() {
    for at in points() {
        let mut regions = Vec::new();
        let mut append = |raw: &[u8], n: i32, guarded| {
            let (kind, span) = if n < 0 { (Write, n..0) } else { (Read, 0..n) };
            regions.push((memory(at, raw, kind, n.abs(), guarded), span));
        };
        for (push, pop, n) in [(0x14, 0x15, 1), (0x18, 0x19, 1), (2, 3, 2)] {
            append(&[push], -n, false);
            append(&[pop], n, false);
        }
        for n in 0..8 {
            append(&[0x28 + n], -2, false);
            append(&[0x38 + n], -4, false);
            append(&[0x48 + n], 2, false);
            append(&[0x58 + n], 4, false);
            append(&[0xe8 + n, 0x0c, 0x80, 0x7f], -4, false);
            append(&[0xf8 + n], -6, false);
        }
        for (p, n) in [(0xc7, 1i32), (0xd7, 2), (0xe7, 4)] {
            for b in [4, 5] {
                let len = if b == 4 { -n } else { n };
                for r in 0..8 {
                    append(&[p + 1 + r, b], len, false);
                }
                for code in (0..=0x3fu8).chain(0xd0..=255).step_by(n as usize) {
                    append(&[p, code, b], len, false);
                }
            }
        }
        for (raw, n) in [
            (&[0x09, 0x83][..], -1),
            (&[0x0b, 0x39, 0xc0], -2),
            (&[0x1c, 0x80, 0x10], -4),
            (&[0x1d, 0x80, 0x10, 1], -4),
            (&[0x1e, 1, 0], -4),
            (&[0x0e], 4),
            (&[0x0f, 0x64, 0x80], 4),
            (&[7], 6),
            (&[0xef, 0x0d], 4),
            (&[0xe7, 0xfc, 0x0d], 4),
            (&[0xc0, 0x15, 4], -1),
            (&[0xd0, 0x15, 4], -2),
            (&[0xf0, 0x15, 4], 1),
            (&[0xf0, 0x15, 6], 2),
        ] {
            append(raw, n, false);
        }
        for cc in 1..16 {
            append(&[0xb0, 0xe0 + cc], -4, cc != 8);
            append(&[0xb0, 0xf0 + cc], 4, cc != 8);
        }
        // 112 extended byte codes, 56 word codes, 28 long codes.
        assert_eq!(regions.len(), 6 + 48 + 2 * (24 + 112 + 56 + 28) + 14 + 30);
        compare::<Tlcs900H>(&regions);
    }
}

#[test]
fn stack_relative_loads_and_updates() {
    let mut wrong = [0; 3];
    for at in points() {
        let saved = [
            memory(at, &[0x14], Write, 1, false),
            memory(at, &[2], Write, 2, false),
            memory(at, &[0x1e, 2, 0], Write, 4, false),
            memory(at, &[0xf8], Write, 6, false),
            memory(at, &[0x15], Read, 1, false),
            memory(at, &[3], Read, 2, false),
            memory(at, &[0x0e], Read, 4, false),
            memory(at, &[7], Read, 6, false),
        ];
        let slots = [-1..0, -2..0, -4..0, -6..0, 0..1, 0..2, 0..4, 0..6];
        let mut check = |raw: &[u8], d: i32, n: i32| {
            let load = memory(at, raw, Read, n, false);
            let range = d..d + n;
            for (other, b) in saved.iter().zip(&slots) {
                let (k, want) = if range == *b {
                    (0, Same)
                } else if range.end <= b.start || b.end <= range.start {
                    (1, Disjoint)
                } else {
                    (2, Overlapping)
                };
                let actual = Tlcs900H::storage_relation(&load, other);
                assert_eq!(actual, Tlcs900H::storage_relation(other, &load));
                wrong[k] += usize::from(want != actual);
            }
        };
        for (prefix, len) in [(0x80, 1), (0x90, 2), (0xa0, 4)] {
            check(&[prefix + 7, 0x20], 0, len);
            check(&[prefix + 0x43, 0xfc, 0x20], 0, len);
            for (code, step) in [(0, 1), (1, 2), (2, 4)] {
                check(&[prefix + 0x44, 0xfc + code, 0x20], -step, len);
                check(&[prefix + 0x45, 0xfc + code, 0x20], 0, len);
            }
            for d in i8::MIN..=i8::MAX {
                check(&[prefix + 15, d as u8, 0x20], i32::from(d), len);
            }
            for d in i16::MIN..=i16::MAX {
                let [lo, hi] = d.to_le_bytes();
                check(&[prefix + 0x43, 0xfd, lo, hi, 0x20], i32::from(d), len);
            }
        }
    }
    assert_eq!(wrong, [0; 3]);
}

// CPU900H-43 specifies each auto-update displacement, but the
// combination with the implicit stack update needs an evaluation order.
// Do not equate either operand to a regular transfer on that basis.
#[test]
fn two_updates_of_xsp_do_not_assume_an_order() {
    let at = At::new(0x200);
    for prefix in [0xc4, 0xc5, 0xd4, 0xd5, 0xf4, 0xf5] {
        for step in 0..3 {
            for op in if prefix >= 0xf4 {
                &[4, 6, 0xe8][..]
            } else {
                &[4][..]
            } {
                let raw = [prefix, 0xfc | step, *op];
                let f = Tlcs900H::decode_with_semantics(&raw, &at).unwrap().1;
                let all: Vec<_> = f
                    .location_accesses
                    .iter()
                    .filter(|a| matches!(a.location, L::Memory(_)))
                    .collect();
                assert_eq!(all.len(), if *op == 0xe8 { 1 } else { 2 });
                let top = memory(at, &[7], Read, 6, false);
                for a in all {
                    assert_eq!(
                        Tlcs900H::storage_relation(&a.location, &top),
                        Unknown,
                        "{raw:02x?}"
                    );
                }
            }
        }
    }
}
