//! Intel 80386 Programmer's Reference Manual (1986), ENTER, LEAVE,
//! PUSHA/POPA and ordinary near and far procedure calls and returns.
//! The code default, operand-size override and SS stack size are independent.

use i386::{
    Address16Base,
    AddressSize::{self, Bits16, Bits32},
    AnalysisPoint, CodeLocation,
    CodeMode::{self, Code16, Code32},
    Displacement, EffectiveAddress as EA,
    GeneralRegister::{self, Doubleword, Word},
    I386Code16, I386Code32, InstructionSemantics, InterruptState, Location, MemoryExtent as Extent,
    MemoryWidth, OffsetAddress as Offset, Register16, Register32, SegmentRegister,
    SegmentSelection, decode_bytes, encode_bytes,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

fn facts(mode: CodeMode, ss: AddressSize, b: &[u8]) -> InstructionSemantics {
    let at = AnalysisPoint::new(CodeLocation::new(0x10, 0x1000), InterruptState::Enabled, ss);
    let op = decode_bytes(b, mode).unwrap().into_instruction();
    assert_eq!(encode_bytes(&op).unwrap(), b);
    match mode {
        Code16 => I386Code16::semantics(&op, &at),
        Code32 => I386Code32::semantics(&op, &at),
    }
    .unwrap()
}

fn cases(mut check: impl FnMut(CodeMode, AddressSize, &[u8], u8)) {
    for ss in [Bits16, Bits32] {
        for (mode, operand_prefix, width) in [
            (Code16, &[][..], 2),
            (Code16, &[0x66], 4),
            (Code32, &[], 4),
            (Code32, &[0x66], 2),
        ] {
            check(mode, ss, operand_prefix, width);
        }
    }
}

fn has(f: &InstructionSemantics, kind: AccessKind, l: Location) -> bool {
    f.location_accesses
        .iter()
        .any(|a| a.kind == kind && a.location == l && a.occurrence == Always)
}
fn bp(width: u8) -> GeneralRegister {
    if width == 2 {
        Word(Register16::Bp)
    } else {
        Doubleword(Register32::Ebp)
    }
}
fn sp(ss: AddressSize) -> GeneralRegister {
    if ss == Bits16 {
        Word(Register16::Sp)
    } else {
        Doubleword(Register32::Esp)
    }
}

fn stack_region(ss: AddressSize, kind: AccessKind, n: u8) -> (Offset, u8) {
    let start = match kind {
        Read => Offset::Stack(ss),
        Write => Offset::StackRelative {
            size: ss,
            displacement: -i16::from(n),
        },
    };
    (start, n)
}

fn memory(f: &InstructionSemantics, kind: AccessKind) -> Vec<(Offset, u8)> {
    f.location_accesses
        .iter()
        .filter_map(|a| match a.location {
            Location::Memory(m) if a.kind == kind => {
                assert_eq!(a.occurrence, Always);
                assert_eq!(m.segment, SegmentSelection::Register(SegmentRegister::Ss));
                let n = match m.extent {
                    Extent::KnownBytes(n) => n,
                    Extent::Operand(MemoryWidth::Word) => 2,
                    Extent::Operand(MemoryWidth::Doubleword) => 4,
                    other => panic!("unexpected stack data {other:?}"),
                };
                Some((m.offset, n))
            }
            _ => None,
        })
        .collect()
}

// Normalize either individual copies or a contiguous interval to bytes.
fn frame_bytes(f: &InstructionSemantics, base_width: u8) -> Vec<i32> {
    let mut actual = Vec::new();
    for (addr, n) in memory(f, Read) {
        let disp = match (addr, base_width) {
            (
                Offset::Effective(EA::Bits16 {
                    base: Address16Base::Bp,
                    displacement,
                }),
                2,
            )
            | (
                Offset::Effective(EA::Bits32 {
                    base: Some(Register32::Ebp),
                    index: None,
                    displacement,
                    ..
                }),
                4,
            ) => displacement,
            _ => panic!("expected a BP/EBP source, got {addr:?}"),
        };
        let d = match disp {
            Displacement::Byte(n) => i32::from(n),
            Displacement::Word(n) => i32::from(n),
            Displacement::Doubleword(n) => n,
            Displacement::None => 0,
            _ => panic!("absolute frame offset"),
        };
        actual.extend(d..d + i32::from(n));
    }
    actual.sort_unstable();
    actual
}

#[test]
fn enter_copies_enclosing_frames_below_the_incoming_frame_pointer() {
    // PRM p. 295. After the old BP, a nonzero level pushes n-1 parent
    // pointers and the new frame pointer. Local storage is only reserved.
    cases(|mode, ss, prefix, width| {
        for level_byte in 0..=255 {
            for extra in [&[][..], &[0x67]] {
                let b = [prefix, extra, &[0xc8, 0x34, 0x12, level_byte]].concat();
                let f = facts(mode, ss, &b);
                let level = level_byte % 32;
                let mut expected = Vec::new();
                let w = i32::from(width);
                for i in 1..level {
                    let address = -i32::from(i) * w;
                    expected.extend(address..address + w);
                }
                expected.sort_unstable();
                assert_eq!(frame_bytes(&f, width), expected, "{b:02X?}");
                assert_eq!(
                    memory(&f, Write),
                    [stack_region(ss, Write, width * (level + 1))]
                );
                for kind in [Read, Write] {
                    assert!(has(&f, kind, Location::GeneralRegister(bp(width))));
                    assert!(has(&f, kind, Location::GeneralRegister(sp(ss))));
                }
            }
        }
    });
}

#[test]
fn leave_reads_the_incoming_stack_sized_frame_pointer_and_pops_the_operand_width() {
    // PRM p. 329. SP/ESP is reassigned before the pop.
    cases(|mode, ss, prefix, width| {
        let f = facts(mode, ss, &[prefix, &[0xc9]].concat());
        let base = if ss == Bits16 { 2 } else { 4 };
        assert_eq!(
            frame_bytes(&f, base),
            (0..i32::from(width)).collect::<Vec<_>>()
        );
        assert!(has(&f, Read, Location::GeneralRegister(bp(base))));
        assert!(!has(&f, Read, Location::GeneralRegister(sp(ss))));
        assert!(has(&f, Write, Location::GeneralRegister(sp(ss))));
        assert!(has(&f, Write, Location::GeneralRegister(bp(width))));
        assert!(memory(&f, Write).is_empty());
    });
}

#[test]
fn all_register_saves_and_restores_use_eight_slots() {
    // PRM POPA/POPAD includes a throwaway pop of the saved SP/ESP.
    cases(|mode, ss, prefix, width| {
        for (op, kind) in [(0x60, Write), (0x61, Read)] {
            let f = facts(mode, ss, &[prefix, &[op]].concat());
            assert_eq!(memory(&f, kind), [stack_region(ss, kind, 8 * width)]);
        }
    });
}

#[test]
fn far_procedures_save_and_restore_cs_in_addition_to_the_offset() {
    cases(|mode, ss, prefix, width| {
        for (op, slots, kind) in [
            (0x9a, 2, Write),
            (0xcb, 2, Read),
            (0xe8, 1, Write),
            (0xc3, 1, Read),
        ] {
            let mut b = prefix.to_vec();
            b.push(op);
            if kind == Write {
                b.resize(
                    b.len() + usize::from(width) + if op == 0x9a { 2 } else { 0 },
                    0,
                );
            }
            let f = facts(mode, ss, &b);
            assert_eq!(
                memory(&f, kind),
                [stack_region(ss, kind, slots * width)],
                "{b:02X?}"
            );
            let cs = Location::SegmentRegister(SegmentRegister::Cs);
            assert_eq!(has(&f, Read, cs), op == 0x9a);
            assert_eq!(has(&f, Write, cs), slots == 2);
        }
    });
}

#[test]
fn far_jumps_and_interrupt_entry_install_a_new_cs() {
    use typed_isa_core::AccessOccurrence::Conditional;

    cases(|mode, ss, prefix, width| {
        let cs = Location::SegmentRegister(SegmentRegister::Cs);
        let mut jump = [prefix, &[0xea]].concat();
        jump.resize(jump.len() + usize::from(width) + 2, 0);
        for bytes in [&jump[..], &[0xff, 0x28], &[0xff, 0x18]] {
            let f = facts(mode, ss, bytes);
            assert!(has(&f, Write, cs), "{bytes:02X?}");
            assert_eq!(has(&f, Read, cs), bytes == [0xff, 0x18]);
        }
        let near = facts(mode, ss, &[0xeb, 0]);
        assert!(!has(&near, Write, cs));
        for (bytes, occurrence) in [(&[0xcd, 0x41][..], Always), (&[0xce], Conditional)] {
            let f = facts(mode, ss, bytes);
            for kind in [Read, Write] {
                assert!(
                    f.location_accesses
                        .iter()
                        .any(|a| a.location == cs && a.kind == kind && a.occurrence == occurrence)
                );
            }
        }
    });
}
