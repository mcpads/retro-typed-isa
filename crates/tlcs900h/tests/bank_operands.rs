//! CPU900H-5, -10, -42 and -45. A physical row consists of four
//! bytes. The fixed rows are placed after the four banks in these masks.
use tlcs900h::{
    AnalysisPoint,
    CurrentBank::{self, Known, Unknown},
    Location, Tlcs900H,
};
use typed_isa_core::{
    AccessKind::Write,
    StaticSemantics,
    StorageRelation::{self, Disjoint, Overlapping, Same},
};

fn destination(bytes: &[u8], current_bank: CurrentBank) -> Location {
    let (_, f) = Tlcs900H::decode_with_semantics(
        bytes,
        &AnalysisPoint {
            location: 0,
            current_bank,
        },
    )
    .unwrap();
    let mut regs = f.location_accesses.into_iter().filter(|a| {
        a.kind == Write
            && !a.location.is_flag_bit()
            && !matches!(a.location, Location::Flags | Location::Memory(_))
    });
    let target = regs.next().unwrap().location;
    assert!(regs.next().is_none());
    target
}

fn compare(a: u128, b: u128) -> StorageRelation {
    if a == b {
        Same
    } else if a & b == 0 {
        Disjoint
    } else {
        Overlapping
    }
}

#[test]
fn compact_extended_and_implicit_operands_use_the_same_selected_register_file() {
    let mut mismatches = [0; 5];
    let mut first = None;
    for (slot, bank) in [Known(0), Known(1), Known(2), Known(3), Unknown]
        .into_iter()
        .enumerate()
    {
        let mut views = Vec::new();
        let mut add = |bytes: &[u8], offset: usize, width: u32| {
            let mut masks = [0u128; 4];
            for (i, b) in masks.iter_mut().enumerate() {
                let selected = match bank {
                    Known(n) => usize::from(n),
                    Unknown => i,
                };
                let pos = match offset / 16 {
                    0..=3 => offset,
                    13 => [48, 0, 16, 32][selected] + offset % 16,
                    14 => [0, 16, 32, 48][selected] + offset % 16,
                    15 => 64 + offset % 16,
                    _ => unreachable!(),
                };
                *b = ((1u128 << width) - 1) << pos;
            }
            views.push((masks, destination(bytes, bank)));
        };
        for (prefix, width) in [(0xc8, 1), (0xd8, 2), (0xe8, 4)] {
            for n in 0..8 {
                let offset = if width == 1 {
                    [1, 0, 5, 4, 9, 8, 13, 12][n]
                } else {
                    4 * n
                };
                add(&[prefix + n as u8, 0xa8], 0xe0 + offset, width);
            }
            for code in (0..64).chain(0xd0..=0xff).step_by(width as usize) {
                add(&[prefix - 1, code as u8, 0xa8], code, width);
            }
        }
        add(&[0xd9, 0x0e], 0xe0, 1); // BS1F A,BC
        add(&[0x18], 0xfc, 4); // PUSH F updates XSP
        assert_eq!(views.len(), 222);
        for &(ma, a) in &views {
            for &(mb, b) in &views {
                let common = compare(ma[0], mb[0]);
                let want = if (1..4).all(|j| compare(ma[j], mb[j]) == common) {
                    common
                } else {
                    StorageRelation::Unknown
                };
                let got = Tlcs900H::storage_relation(&a, &b);
                if got != want {
                    mismatches[slot] += 1;
                    first.get_or_insert((bank, a, b, got, want));
                }
            }
        }
    }
    assert_eq!(mismatches, [0; 5], "first {first:?}");
}

// CPU900H-17..20, -45. The pointer and index may be in different
// banks. Selectors in the instruction remain unmodified.
#[test]
fn indexed_and_updating_addresses_resolve_each_register_in_its_own_bank() {
    use tlcs900h::{GeneralRegister, OperandSize::*, RegisterLocation};
    use typed_isa_core::AccessKind::Read;
    let ext = |code, size| {
        Location::Register(RegisterLocation::Extended {
            register: GeneralRegister::new(code).unwrap(),
            size,
        })
    };
    for (bank, previous) in [(0, 3), (1, 0), (2, 1), (3, 2)] {
        let at = AnalysisPoint::with_current_bank(0x20000, bank);
        for (rel, abs) in [(0xd0, previous * 16), (0xe0, bank * 16)] {
            for n in [0, 4, 8, 12] {
                let base = ext(abs + n, Long);
                let facts = |bytes: &[u8]| {
                    Tlcs900H::decode_with_semantics(bytes, &at)
                        .unwrap()
                        .1
                        .location_accesses
                };
                for op in [0xc4, 0xc5] {
                    for step in 0..3 {
                        let a = facts(&[op, rel + n + step, 0x27]); // LD L,(±xrr)
                        for k in [Read, Write] {
                            assert!(a.iter().any(|x| x.kind == k && x.location == base));
                        }
                    }
                }
                for (code, size) in [(3, Byte), (7, Word)] {
                    for (i, j) in [(0xd0, previous * 16), (0xe0, bank * 16)] {
                        for m in (0..16).step_by(if code == 3 { 1 } else { 2 }) {
                            let a = facts(&[0xc3, code, rel + n, i + m, 0x27]);
                            for l in [base, ext(j + m, size)] {
                                assert!(a.iter().any(|x| x.kind == Read && x.location == l));
                            }
                        }
                    }
                }
            }
        }
    }
}
