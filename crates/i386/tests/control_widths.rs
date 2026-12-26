//! Intel 80386 PRM §§16.2, 16.4, CALL pp. 275–276, Jcc pp. 317–318,
//! JMP p. 319 and LOOP p. 340. The operand size controls the taken
//! offset and the return address. The address size selects CX or ECX.
//! The source instruction must fit even when its successor wraps.
use i386::{
    AddressSize, AnalysisPoint, CodeLocation, GeneralRegister as G, I386Code16, I386Code32,
    InstructionSemantics, InterruptState, Location as L, Register16, Register32,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    ControlAction::{LinkedTransfer, Transfer},
    ControlTarget::Direct,
    StaticSemantics,
};

fn point(offset: u32) -> AnalysisPoint {
    AnalysisPoint::new(
        CodeLocation::new(8, offset),
        InterruptState::Enabled,
        AddressSize::Bits32,
    )
}

fn facts(code16: bool, offset: u32, b: &[u8]) -> InstructionSemantics {
    let at = point(offset);
    let (d, f) = if code16 {
        I386Code16::decode_with_semantics(b, &at).unwrap()
    } else {
        I386Code32::decode_with_semantics(b, &at).unwrap()
    };
    assert_eq!(d.source().as_slice(), b);
    f
}

#[test]
fn rel8_takes_its_ip_width_from_operand_size_even_for_a_loop() {
    // The first byte after the instruction is at 0xFFFF. Adding one
    // crosses the boundary only on the taken path. Only 66 changes IP width.
    let cx = G::Word(Register16::Cx);
    let ecx = G::Doubleword(Register32::Ecx);
    for (code16, prefixes, target, counter) in [
        (true, &[][..], 0, cx),
        (true, &[0x66], 0x10000, cx),
        (true, &[0x67], 0, ecx),
        (true, &[0x66, 0x67], 0x10000, ecx),
        (false, &[], 0x10000, ecx),
        (false, &[0x66], 0, ecx),
        (false, &[0x67], 0x10000, cx),
        (false, &[0x66, 0x67], 0, cx),
    ] {
        for opcode in (0x70..=0x7f).chain(0xe0..=0xe3).chain([0xeb]) {
            let b = [prefixes, &[opcode, 1]].concat();
            let f = facts(code16, 0xffff - b.len() as u32, &b);
            assert_eq!(
                f.control_flow.action,
                Transfer {
                    target: Direct(point(target))
                },
                "{code16} {b:02X?}"
            );
            assert_eq!(
                f.control_flow.fallthrough,
                (opcode != 0xeb).then(|| point(0xffff))
            );
            let counter_uses = f
                .location_accesses
                .iter()
                .filter_map(|a| match a.location {
                    L::GeneralRegister(r) => Some((r, a.kind, a.occurrence)),
                    _ => None,
                })
                .collect::<Vec<_>>();
            let mut expected = vec![];
            if (0xe0..=0xe3).contains(&opcode) {
                expected.push((counter, Read, Always));
            }
            if (0xe0..=0xe2).contains(&opcode) {
                expected.push((counter, Write, Always));
            }
            assert_eq!(counter_uses.len(), expected.len(), "{code16} {b:02X?}");
            for access in expected {
                assert!(
                    counter_uses.contains(&access),
                    "{code16} {b:02X?} {access:?}"
                );
            }
        }
    }
}

#[test]
fn taken_offsets_and_sequential_offsets_can_have_different_widths() {
    for (code16, start, b, target, next) in [
        (
            false,
            0x1234_0000,
            &[0x66, 0x75, 0xfc][..],
            0xffff,
            0x1234_0003,
        ),
        (true, 0, &[0x66, 0x75, 0xfc], u32::MAX, 3),
        (true, 0xfffd, &[0x66, 0x75, 0], 0x10000, 0),
        (true, 0xfff9, &[0x66, 0x0f, 0x85, 1, 0, 0, 0], 0x10001, 0),
    ] {
        let f = facts(code16, start, b);
        assert_eq!(f.control_flow.fallthrough, Some(point(next)));
        assert_eq!(
            f.control_flow.action,
            Transfer {
                target: Direct(point(target))
            },
            "{b:02X?}"
        );
    }
}

#[test]
fn calls_save_the_offset_selected_by_the_operand_size() {
    for (code16, start, b, saved, direct) in [
        (
            false,
            0x1234_0100,
            &[0x66, 0xe8, 1, 0][..],
            0x104,
            Some((8, 0x105)),
        ),
        (false, 0x1234_0100, &[0x66, 0xff, 0xd0], 0x103, None),
        (
            false,
            0x1234_0100,
            &[0x66, 0x9a, 0x10, 0, 0x20, 0],
            0x106,
            Some((0x20, 0x10)),
        ),
        (false, 0x1234_0100, &[0x66, 0xff, 0x18], 0x103, None),
        (
            true,
            0xfffa,
            &[0x66, 0xe8, 1, 0, 0, 0],
            0x10000,
            Some((8, 0x10001)),
        ),
        (true, 0xfffd, &[0x66, 0xff, 0xd0], 0x10000, None),
        (true, 0xfffd, &[0xe8, 1, 0], 0, Some((8, 1))),
        (
            false,
            0x1234_0100,
            &[0xe8, 1, 0, 0, 0],
            0x1234_0105,
            Some((8, 0x1234_0106)),
        ),
    ] {
        let f = facts(code16, start, b);
        let LinkedTransfer {
            target,
            return_site,
        } = f.control_flow.action
        else {
            panic!("{b:02X?}")
        };
        assert_eq!(return_site, point(saved), "{b:02X?}");
        let actual = match target {
            Direct(p) => Some((p.location.selector(), p.location.offset())),
            typed_isa_core::ControlTarget::Indirect(_) => None,
        };
        assert_eq!(actual, direct, "{b:02X?}");
    }
}
