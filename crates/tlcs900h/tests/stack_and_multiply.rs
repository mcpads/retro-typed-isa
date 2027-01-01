//! Toshiba TLCS-900/H CPU manual. Page numbers and expected operand roles
//! follow the instruction descriptions, including the register table on p. 42.

use tlcs900h::{
    AnalysisPoint, CurrentBank, CurrentRegister, EffectiveAddress, GeneralRegister, ImplicitState,
    IndirectTarget, InstructionSemantics, Location, MemoryAddress, MemoryLocation, OperandSize,
    RegisterLocation, Tlcs900H,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always, Conditional},
    ControlAction, ControlTarget, LocationAccess, StaticSemantics, TypedIsa,
};

const XSP: Location = Location::Implicit(ImplicitState::StackPointer);
const AT: AnalysisPoint = AnalysisPoint::with_current_bank(0x1000, 2);

fn analyze(bytes: &[u8]) -> InstructionSemantics {
    let decoded = Tlcs900H::decode_one(bytes, &AT.location).unwrap();
    assert_eq!(decoded.source().as_slice(), bytes);
    Tlcs900H::semantics(decoded.instruction(), &AT).unwrap()
}

fn long(index: u8) -> Location {
    Location::Register(RegisterLocation::Current {
        bank: CurrentBank::Known(2),
        register: CurrentRegister::new(index).unwrap(),
        size: OperandSize::Long,
    })
}

fn memory(address: EffectiveAddress, byte_len: u8) -> Location {
    Location::Memory(MemoryLocation { address, byte_len })
}

fn stack(kind: AccessKind, width: u8) -> Location {
    memory(
        if kind == Write {
            EffectiveAddress::StackPush
        } else {
            EffectiveAddress::Stack
        },
        width,
    )
}

fn effect(
    location: Location,
    kind: AccessKind,
    occurrence: AccessOccurrence,
) -> LocationAccess<Location> {
    LocationAccess {
        location,
        kind,
        occurrence,
    }
}

// The protocol reports sets, so changing the reporting order cannot change the answer.
fn check_effects(facts: &InstructionSemantics, expected: &[LocationAccess<Location>]) {
    let actual = &facts.location_accesses;
    for access in expected {
        assert!(actual.contains(access), "missing {access:?} in {actual:?}");
    }
    for access in actual {
        assert!(
            expected.contains(access),
            "unexpected {access:?} in {expected:?}"
        );
    }
    assert!(facts.static_references.is_empty());
}

#[test]
fn push_and_pop_transfer_bytes_for_a_and_f_but_words_for_sr() {
    // pp. 119, 121–123. F is the flag byte, SR is the whole status register.
    for (push, pop, register, width) in [
        (
            0x14,
            0x15,
            Location::Register(RegisterLocation::Current {
                bank: CurrentBank::Known(2),
                register: CurrentRegister::new(1).unwrap(), // A
                size: OperandSize::Byte,
            }),
            1,
        ),
        (0x18, 0x19, Location::Flags, 1),
        (0x02, 0x03, Location::Status, 2),
    ] {
        for (opcode, reg_kind, stack_kind) in [(push, Read, Write), (pop, Write, Read)] {
            check_effects(
                &analyze(&[opcode]),
                &[
                    effect(register, reg_kind, Always),
                    effect(XSP, Read, Always),
                    effect(XSP, Write, Always),
                    effect(stack(stack_kind, width), stack_kind, Always),
                ],
            );
        }
    }
}

#[test]
fn calr_saves_the_three_byte_instructions_return_site_as_a_longword() {
    // p. 58. The target is $ + 3 - 4, the stacked PC is $ + 3.
    let facts = analyze(&[0x1e, 0xfc, 0xff]);
    assert_eq!(
        facts.control_flow.action,
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(AnalysisPoint::with_current_bank(0x0fff, 2)),
            return_site: AnalysisPoint::with_current_bank(0x1003, 2),
        }
    );
    assert_eq!(facts.control_flow.fallthrough, None);
    check_effects(
        &facts,
        &[
            effect(XSP, Read, Always),
            effect(XSP, Write, Always),
            effect(stack(Write, 4), Write, Always),
        ],
    );
}

#[test]
fn link_saves_the_frame_register_and_unlk_restores_through_its_input_value() {
    // pp. 100, 151. The example reserves 40h bytes after saving XIZ.
    // The extended form uses the same operation with an explicit long register.
    let ext = GeneralRegister::new(0x04).unwrap();
    for (prefix, frame, source) in [
        (
            &[0xee][..],
            long(6),
            MemoryAddress::CurrentIndirect(CurrentRegister::new(6).unwrap()),
        ),
        (
            &[0xe7, 0x04],
            Location::Register(RegisterLocation::Extended {
                register: ext,
                size: OperandSize::Long,
            }),
            MemoryAddress::Register(ext),
        ),
    ] {
        check_effects(
            &analyze(&[prefix, &[0x0c, 0xc0, 0xff]].concat()),
            &[
                effect(frame, Read, Always),
                effect(frame, Write, Always),
                effect(XSP, Read, Always),
                effect(XSP, Write, Always),
                effect(stack(Write, 4), Write, Always),
            ],
        );
        check_effects(
            &analyze(&[prefix, &[0x0d]].concat()),
            &[
                effect(frame, Read, Always),
                effect(frame, Write, Always),
                effect(XSP, Write, Always),
                effect(memory(EffectiveAddress::Operand(source), 4), Read, Always),
            ],
        );
    }
}

#[test]
fn mula_uses_two_word_pointers_and_the_encoded_long_accumulator() {
    // p. 110. The example points XDE at 100h and XHL at 200h. They need
    // not be adjacent. XHL also changes when it is not the destination.
    let word_at = |index| {
        memory(
            EffectiveAddress::Operand(MemoryAddress::CurrentIndirect(
                CurrentRegister::new(index).unwrap(),
            )),
            2,
        )
    };
    let extended = GeneralRegister::new(0x04).unwrap();
    for (bytes, destination) in [
        (&[0xdc, 0x19][..], long(4)), // MULA XIX
        (&[0xda, 0x19], long(2)),     // destination also supplies the XDE address
        (&[0xdb, 0x19], long(3)),     // destination also supplies the XHL address
        (
            &[0xd7, 0x04, 0x19],
            Location::Register(RegisterLocation::Extended {
                register: extended,
                size: OperandSize::Long,
            }),
        ),
    ] {
        check_effects(
            &analyze(bytes),
            &[
                effect(long(2), Read, Always),
                effect(long(3), Read, Always),
                effect(long(3), Write, Always),
                effect(word_at(2), Read, Always),
                effect(word_at(3), Read, Always),
                effect(destination, Read, Always),
                effect(destination, Write, Always),
                effect(Location::SignFlag, Write, Always),
                effect(Location::ZeroFlag, Write, Always),
                effect(Location::ParityOverflowFlag, Write, Always),
            ],
        );
    }
}

#[test]
fn only_a_taken_jump_or_call_uses_the_register_target() {
    // CPU900H-57, -85. B0 supplies XWA for these two opcode families.
    for op in [0xd0, 0xe0] {
        for (cc, expected) in [(0, None), (7, Some(Conditional)), (8, Some(Always))] {
            let facts = analyze(&[0xb0, op | cc]);
            let target: Vec<_> = facts
                .location_accesses
                .into_iter()
                .filter(|a| matches!(a.location, Location::Register(_)))
                .collect();
            assert_eq!(
                target,
                expected.map(|when| effect(long(0), Read, when)).as_slice()
            );
        }
    }
}

#[test]
fn call_and_ret_guard_the_stack_and_the_transfer_with_the_same_condition() {
    // pp. 44, 57, 127. CALL uses a direct address, so neither form has
    // a register operand. B0 in RET cc is a fixed part of its opcode.
    for cc in 0..=15 {
        for (bytes, kind) in [
            (&[0xf2, 0x56, 0x34, 0x12, 0xe0 | cc][..], Write),
            (&[0xb0, 0xf0 | cc][..], Read),
        ] {
            let next = AnalysisPoint::with_current_bank(0x1000 + bytes.len() as u32, 2);
            let facts = analyze(bytes);
            assert_eq!(facts.control_flow.fallthrough, (cc != 8).then_some(next));
            if cc == 0 {
                assert_eq!(facts.control_flow.action, ControlAction::Continue);
                check_effects(&facts, &[]);
                continue;
            }
            let action = match kind {
                Write => ControlAction::LinkedTransfer {
                    target: ControlTarget::Direct(AnalysisPoint::with_current_bank(0x12_3456, 2)),
                    return_site: next,
                },
                Read => ControlAction::Return {
                    target: IndirectTarget::StackReturn,
                },
            };
            assert_eq!(facts.control_flow.action, action);
            let when = if cc == 8 { Always } else { Conditional };
            let mut expected = vec![
                effect(XSP, Read, when),
                effect(XSP, Write, when),
                effect(stack(kind, 4), kind, when),
            ];
            // CPU900H-44. Each inverse condition uses the same inputs.
            use Location::{CarryFlag as C, ParityOverflowFlag as V, SignFlag as S, ZeroFlag as Z};
            let flags: &[Location] = match cc % 8 {
                0 => &[],
                1 => &[S, V],
                2 => &[S, V, Z],
                3 => &[C, Z],
                4 => &[V],
                5 => &[S],
                6 => &[Z],
                _ => &[C],
            };
            for &flag in flags {
                expected.push(effect(flag, Read, Always));
            }
            check_effects(&facts, &expected);
        }
    }
}
