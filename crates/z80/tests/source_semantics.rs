//! Selected semantic facts independently grounded in the Zilog UM0080
//! instruction descriptions.

use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, ReferenceKind, StaticSemantics,
    StorageRelation,
};
use z80::{
    ByteRegister, Condition, Flag, IndirectTarget, Instruction, Location, MemoryAddress, Reference,
    Register16, Z80,
};

fn has(semantics: &z80::InstructionSemantics, location: Location, kind: AccessKind) -> bool {
    semantics
        .location_accesses
        .iter()
        .any(|access| access.location == location && access.kind == kind)
}

#[test]
fn conditions_use_the_documented_flag_and_polarity() {
    use Condition::*;
    for (when_clear, when_set, flag) in [
        (Nz, Z, Flag::Zero),
        (Nc, C, Flag::Carry),
        (Po, Pe, Flag::ParityOverflow),
        (P, M, Flag::Sign),
    ] {
        assert_eq!(when_clear.flag_test(), (flag, false));
        assert_eq!(when_set.flag_test(), (flag, true));
        for c in [when_clear, when_set] {
            let facts = Z80::semantics(&Instruction::JpCond(c, 0x1234), &0).unwrap();
            assert!(has(&facts, Location::Flag(flag), AccessKind::Read));
        }
    }
    assert_eq!(
        Register16::Hl.byte_registers(),
        Some((ByteRegister::H, ByteRegister::L))
    );
    assert_eq!(Register16::Sp.byte_registers(), None);
    assert_eq!(z80::ByteOperand::IndirectHl.register(), None);
}

#[test]
fn register_pairs_expand_to_physical_bytes_and_flags_overlap_f() {
    let semantics = Z80::semantics(&Instruction::AddHLRR(Register16::Bc), &0).unwrap();
    for byte in [
        ByteRegister::B,
        ByteRegister::C,
        ByteRegister::H,
        ByteRegister::L,
    ] {
        assert!(has(
            &semantics,
            Location::ByteRegister(byte),
            AccessKind::Read
        ));
    }
    assert_eq!(
        Z80::storage_relation(
            &Location::ByteRegister(ByteRegister::F),
            &Location::Flag(Flag::Carry)
        ),
        StorageRelation::Overlapping
    );
}

#[test]
fn conditional_calls_and_returns_guard_stack_effects() {
    let call = Z80::semantics(&Instruction::CallCond(Condition::Nz, 0x3456), &0x1000).unwrap();
    assert_eq!(
        call.control_flow.action,
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(0x3456),
            return_site: 0x1003,
        }
    );
    assert_eq!(call.control_flow.fallthrough, Some(0x1003));
    assert!(call.location_accesses.iter().any(|access| {
        access.location
            == Location::Memory {
                address: MemoryAddress::SpMinusTwo,
                byte_len: 2,
            }
            && access.kind == AccessKind::Write
            && access.occurrence == AccessOccurrence::Conditional
    }));

    let ret = Z80::semantics(&Instruction::RetCond(Condition::C), &0).unwrap();
    assert_eq!(
        ret.control_flow.action,
        ControlAction::Return {
            target: IndirectTarget::Stack
        }
    );
    assert_eq!(ret.control_flow.fallthrough, Some(1));
}

#[test]
fn repeat_instructions_expose_the_manual_loop_edge_and_updates() {
    let semantics = Z80::semantics(&Instruction::Ldir, &0x2000).unwrap();
    assert_eq!(
        semantics.control_flow.action,
        ControlAction::Transfer {
            target: ControlTarget::Direct(0x2000)
        }
    );
    assert_eq!(semantics.control_flow.fallthrough, Some(0x2002));
    assert!(has(
        &semantics,
        Location::Memory {
            address: MemoryAddress::Hl,
            byte_len: 1,
        },
        AccessKind::Read
    ));
    assert!(has(
        &semantics,
        Location::Memory {
            address: MemoryAddress::De,
            byte_len: 1,
        },
        AccessKind::Write
    ));
}

#[test]
fn absolute_memory_and_immediate_port_operands_produce_typed_references() {
    let memory = Z80::semantics(&Instruction::LdAAddr(0xff10), &0).unwrap();
    assert_eq!(
        memory.static_references[0].target,
        Reference::Memory {
            address: 0xff10,
            byte_len: 1
        }
    );
    assert_eq!(memory.static_references[0].kind, ReferenceKind::Read);

    let port = Z80::semantics(&Instruction::OutPortA(0x7f), &0).unwrap();
    assert_eq!(
        port.static_references[0].target,
        Reference::PortImmediateLow(0x7f)
    );
    assert_eq!(port.static_references[0].kind, ReferenceKind::Write);
}

#[test]
fn retn_restores_interrupt_enable_state_in_addition_to_the_stack_target() {
    let semantics = Z80::semantics(&Instruction::Retn, &0).unwrap();
    assert!(has(&semantics, Location::Iff2, AccessKind::Read));
    assert!(has(&semantics, Location::Iff1, AccessKind::Write));
}

#[test]
fn sequence_splits_backward_targets_and_preserves_calls_accesses_and_references() {
    use typed_isa_core::{Destination, DirectControlKind, EdgeKind};
    let instructions = [
        (0x1000, Instruction::Nop),
        (0x1001, Instruction::LdAAddr(0xff10)),
        (0x1004, Instruction::JrCond(Condition::Nz, -5)),
        (0x1006, Instruction::CallCond(Condition::Nz, 0x3000)),
        (0x1009, Instruction::OutPortA(0x7f)),
        (0x100b, Instruction::Ret),
    ];
    let code = Z80::analyze_sequence(instructions.iter().map(|(pc, ins)| (*pc, ins))).unwrap();
    assert_eq!(code.basic_blocks(), [0..1, 1..3, 3..4, 4..6]);
    assert_eq!(
        code.direct_transfers()
            .map(|e| (e.source, e.kind, e.target, e.destination))
            .collect::<Vec<_>>(),
        [
            (
                2,
                EdgeKind::Direct(DirectControlKind::Transfer),
                0x1001,
                Destination::Internal(1)
            ),
            (
                3,
                EdgeKind::Direct(DirectControlKind::LinkedTransfer),
                0x3000,
                Destination::External
            ),
        ]
    );
    // The non-taken path and a potential return are different obligations.
    for kind in [EdgeKind::ReturnSite, EdgeKind::Fallthrough] {
        assert!(
            code.edges().iter().any(|e| e.source == 3
                && e.kind == kind
                && e.destination == Destination::Internal(4))
        );
    }
    assert!(
        code.control_boundaries()
            .any(|(index, flow)| index == 5 && matches!(flow.action, ControlAction::Return { .. }))
    );
    assert_eq!(
        code.static_references()
            .map(|(i, r)| (i, r.kind))
            .collect::<Vec<_>>(),
        [(1, ReferenceKind::Read), (4, ReferenceKind::Write)]
    );
    let stack = Location::Memory {
        address: MemoryAddress::SpMinusTwo,
        byte_len: 2,
    };
    assert!(code.location_accesses().any(|(i, a)| i == 3
        && a.location == stack
        && a.occurrence == AccessOccurrence::Conditional
        && a.kind == AccessKind::Write));
    let pop = Location::Memory {
        address: MemoryAddress::Sp,
        byte_len: 2,
    };
    assert!(code.may_read::<Z80>(&pop));
    assert!(code.may_write::<Z80>(&stack));
    assert!(!code.may_write::<Z80>(&Location::ByteRegister(ByteRegister::H)));
    let port = Location::Port(z80::PortAddress::Bc);
    assert!(code.may_write::<Z80>(&port)); // BC can name the immediate port.
    assert!(!code.may_read::<Z80>(&port));
    assert!(Z80::analyze_sequence([]).unwrap().basic_blocks().is_empty());
}

#[test]
fn decimal_adjust_reads_the_operation_direction_without_overwriting_it() {
    // Zilog UM008011-0816, DAA selection table and "Condition Bits Affected".
    use Flag::{Carry, HalfCarry, ParityOverflow, Sign, Subtract, Zero};
    use typed_isa_core::{
        AccessKind::{Read, Write},
        TypedIsa,
    };
    let decoded = Z80::decode_one(&[0x27], &0x1000).unwrap();
    let facts = Z80::semantics(decoded.instruction(), &0x1000).unwrap();
    for flag in [Sign, Zero, HalfCarry, ParityOverflow, Subtract, Carry] {
        let l = Location::Flag(flag);
        assert_eq!(
            has(&facts, l, Read),
            matches!(flag, HalfCarry | Subtract | Carry),
            "read {flag:?}"
        );
        assert_eq!(has(&facts, l, Write), flag != Subtract, "write {flag:?}");
    }
    for kind in [Read, Write] {
        assert!(has(&facts, Location::ByteRegister(ByteRegister::A), kind));
    }
}

// UM0080 ADD IX,rr / ADD IY,rr. In DD 29 and FD 29 both inputs
// name the index, so neither half of HL may appear as an input.
#[test]
fn indexed_self_add_only_reads_the_selected_pair() {
    use ByteRegister::*;
    for (prefix, index) in [(0xdd, [IxHigh, IxLow]), (0xfd, [IyHigh, IyLow])] {
        let op = z80::decode_bytes(&[prefix, 0x29])
            .unwrap()
            .into_instruction();
        let facts = Z80::semantics(&op, &0).unwrap();
        for byte in [H, L, IxHigh, IxLow, IyHigh, IyLow] {
            for kind in [AccessKind::Read, AccessKind::Write] {
                assert_eq!(
                    has(&facts, Location::ByteRegister(byte), kind),
                    index.contains(&byte),
                    "{op:?}, {byte:?}, {kind:?}"
                );
            }
        }
    }
}
