//! Intel 80386 PRM §2.2 and PUSH, POP, CALL, RET, PUSHA,
//! POPA, ENTER. NEC V Series manual pp. 118–121 and V30MZ
//! Hardware manual p. 15. Each comparison uses one common entry SP.
//! The reference intervals depend solely on the opcode and widths.
use std::ops::Range;
use typed_isa_core::{AccessKind::*, StaticSemantics, StorageRelation::*};

fn compare<C: StaticSemantics>(regions: &[(C::Location, Range<i32>)]) {
    let mut wrong = [0usize; 3];
    for (l, a) in regions {
        for (r, b) in regions {
            let (index, want) = if a == b {
                (0, Same)
            } else if a.clone().any(|n| b.contains(&n)) {
                (1, Overlapping)
            } else {
                (2, Disjoint)
            };
            let got = C::storage_relation(l, r);
            if got != want {
                if wrong[index] == 0 {
                    eprintln!(
                        "{} {a:?} {b:?} ({l:?} {r:?}) got {got:?}, need {want:?}",
                        C::PROFILE_ID
                    );
                }
                wrong[index] += 1;
            }
        }
    }
    assert_eq!(wrong, [0; 3]);
}

fn nec(mz: bool) {
    use v30::{AnalysisPoint, CodeLocation, InterruptState, Location, V30};
    use v30mz::V30Mz;
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x100,
            off: 0x200,
        },
        InterruptState::Enabled,
    );
    let mut regions = Vec::new();
    let mut add = |raw: &[u8], span: Range<i32>| {
        let f = if mz {
            V30Mz::decode_with_semantics(raw, &at).unwrap().1
        } else {
            V30::decode_with_semantics(raw, &at).unwrap().1
        };
        let kind = if span.start < 0 { Write } else { Read };
        let mut memory = f
            .location_accesses
            .iter()
            .filter(|a| matches!(a.location, Location::Memory(_)) && a.kind == kind);
        let entry = memory.next().unwrap();
        assert!(memory.next().is_none());
        regions.push((entry.location.clone(), span));
    };
    for b in 0x50..0x58 {
        add(&[b], -2..0);
        add(&[b + 8], 0..2);
    }
    add(&[0x9c], -2..0);
    add(&[0x9d], 0..2);
    add(&[0x9a, 1, 2, 3, 4], -4..0);
    add(&[0xcb], 0..4);
    add(&[0xe8, 0, 0], -2..0);
    add(&[0xc3], 0..2);
    add(&[0xcf], 0..6);
    add(&[0x60], -16..0);
    if mz {
        add(&[0x61], 0..16);
    }
    for level in 0..=if mz { 255u8 } else { 126 } {
        let slots = 1 + i32::from(if mz { level % 32 } else { level });
        add(&[0xc8, 0, 0, level], -2 * slots..0);
    }
    if mz {
        compare::<V30Mz>(&regions)
    } else {
        compare::<V30>(&regions)
    }
}

#[test]
fn v30_stack_intersections() {
    nec(false)
}
#[test]
fn mz_stack_intersections() {
    nec(true)
}

#[test]
fn intel_stack_intersections() {
    use i386::{
        AddressSize::*, AnalysisPoint, CodeLocation, I386Code16, I386Code32, InterruptState,
        Location,
    };
    for ss in [Bits16, Bits32] {
        let at = AnalysisPoint::new(CodeLocation::new(0x5, 0x1000), InterruptState::Enabled, ss);
        let mut regions = Vec::new();
        for wide in [false, true] {
            for p in [
                &[][..],
                &[0x66],
                &[0x67],
                &[0x67, 0x66],
                &[0x2e, 0x66, 0x67],
            ] {
                let w = if wide ^ p.contains(&0x66) { 4 } else { 2 };
                let mut add = |op: &[u8], slots: i32| {
                    let b = [p, op].concat();
                    let f = if wide {
                        I386Code32::decode_with_semantics(&b, &at).unwrap().1
                    } else {
                        I386Code16::decode_with_semantics(&b, &at).unwrap().1
                    };
                    let kind = if slots < 0 { Write } else { Read };
                    let mut memory = f
                        .location_accesses
                        .iter()
                        .filter(|a| matches!(a.location, Location::Memory(_)) && a.kind == kind);
                    let entry = memory.next().unwrap();
                    assert!(memory.next().is_none());
                    regions.push((entry.location, (slots * w).min(0)..(slots * w).max(0)));
                };
                for b in 0x50..0x58 {
                    add(&[b], -1);
                    add(&[b + 8], 1);
                }
                for (op, slots) in [
                    (0x9c, -1),
                    (0x9d, 1),
                    (0x60, -8),
                    (0x61, 8),
                    (0xcb, 2),
                    (0xc3, 1),
                    (0xcf, 3),
                ] {
                    add(&[op], slots);
                }
                add(&[0x9a, 1, 2, 3, 4, 5, 6][..3 + w as usize], -2);
                add(&[0xe8, 0, 0, 0, 0][..1 + w as usize], -1);
                for level in 0..32 {
                    add(&[0xc8, 0x10, 0, level], -1 - i32::from(level));
                }
            }
        }
        compare::<I386Code16>(&regions);
        compare::<I386Code32>(&regions);
    }
}

#[test]
fn stack_wrap_uses_the_descriptor_width() {
    use i386::{
        AddressSize::*, I386Code16, I386Code32, Location, MemoryExtent::*, MemoryLocation,
        OffsetAddress::*, SegmentRegister::Ss, SegmentSelection::Register,
    };
    let region = |size, displacement| {
        Location::Memory(MemoryLocation {
            segment: Register(Ss),
            offset: StackRelative { size, displacement },
            extent: KnownBytes(2),
        })
    };
    for (a, b, want) in [
        (Bits16, Bits16, Overlapping),
        (Bits32, Bits32, Disjoint),
        (Bits16, Bits32, Unknown),
        (Bits32, Bits16, Unknown),
    ] {
        let x = region(a, i16::MAX);
        let y = region(b, i16::MIN);
        assert_eq!(I386Code16::storage_relation(&x, &y), want);
        assert_eq!(I386Code32::storage_relation(&y, &x), want);
    }
    for size in [Bits16, Bits32] {
        let top = Location::Memory(MemoryLocation {
            segment: Register(Ss),
            offset: Stack(size),
            extent: Operand(i386::MemoryWidth::Word),
        });
        assert_eq!(I386Code16::storage_relation(&region(size, 0), &top), Same);
    }
}

mod byte;

mod mos;

mod tlcs;
