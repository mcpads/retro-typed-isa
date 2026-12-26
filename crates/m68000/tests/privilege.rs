//! MC68000UM §2, §§6.1.2, 6.3.5–7 and Table 6-2. The §6.3.7 list
//! incorrectly limits MOVE to SR to the 68010. The §2 operation table,
//! §6.1.2 and M68000PRM pp. 4-125 and 6-19 agree on the two directions.
use m68000::{
    AddressRegisterLocation as Bank, AnalysisPoint, Assembler, CodeLocation, IndirectTarget,
    Location as L, Mc68000, MemoryAddress as M,
    PrivilegeMode::{self, *},
    Reference,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    ControlAction as Action, ControlBoundary as Boundary, ControlTarget as Target, ReferenceKind,
    StaticSemantics,
};

fn at(mode: PrivilegeMode) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(0x1000), mode)
}
fn bytes(op: u16) -> Vec<u8> {
    [op.to_be_bytes(), [0x00, 0x10]].concat()
}

#[test]
fn user_privilege_violation_stacks_faulting_pc_on_ssp_before_any_operand_access() {
    for op in [
        0x007c, 0x027c, 0x0a7c, 0x46d8, 0x46fc, 0x4e60, 0x4e68, 0x4e70, 0x4e72, 0x4e73,
    ] {
        let (decoded, f) = Mc68000::decode_with_semantics(&bytes(op), &at(User)).unwrap();
        assert!(
            matches!(f.control_flow.action,Action::Boundary(Boundary::Trap{
            target:Some(Target::Indirect(IndirectTarget::ExceptionVector{vector:8,table_address:32})),
            resume:Some(pc),..}) if pc==at(User)),
            "{op:04x}"
        );
        assert_eq!(f.control_flow.fallthrough, None);
        let mut memory = Vec::new();
        for a in f.location_accesses {
            assert_eq!(a.occurrence, Always);
            match a.location {
                L::Memory(m) => memory.push((a.kind, m.address, m.element_byte_len)),
                L::AddressRegister(Bank::SupervisorStackPointer) | L::StatusRegister => {}
                other => panic!("unexpected {op:04x} effect {other:?}"),
            }
        }
        assert_eq!(
            memory,
            [
                (Write, M::StackFrame(Bank::SupervisorStackPointer), 6),
                (Read, M::Absolute(32), 4)
            ]
        );
        assert!(Mc68000::semantics(decoded.instruction(), &at(Unknown)).is_err());
        assert!(Mc68000::semantics(decoded.instruction(), &at(Supervisor)).is_ok());
        Assembler::new()
            .emit(*decoded.instruction())
            .assemble(at(User).location)
            .unwrap();
    }
}

#[test]
fn original_68000_can_read_sr_and_write_ccr_in_user_mode() {
    for op in [0x40c0, 0x44c0, 0x003c, 0x023c, 0x0a3c] {
        let (_, f) = Mc68000::decode_with_semantics(&bytes(op), &at(User)).unwrap();
        assert_eq!(f.control_flow.action, Action::Continue);
        assert_eq!(f.control_flow.fallthrough.unwrap().privilege, User);
    }
}

#[test]
fn immediate_move_to_sr_selects_the_next_stack_bank() {
    for (high, mode) in [
        (0, User),
        (0x20, Supervisor),
        (0xdf, User),
        (0xff, Supervisor),
    ] {
        let (_, f) =
            Mc68000::decode_with_semantics(&[0x46, 0xfc, high, 0x1f], &at(Supervisor)).unwrap();
        assert_eq!(f.control_flow.fallthrough.unwrap().privilege, mode);
    }
}

#[test]
fn vector_fetch_has_a_fixed_address_even_when_the_handler_is_unknown() {
    for (op, mode, address, occ) in [
        (0x4afc, User, 0x10, Always),
        (0x80c1, Supervisor, 0x14, Conditional),
        (0x4181, User, 0x18, Conditional),
        (0x4e76, User, 0x1c, Conditional),
        (0x4e70, User, 0x20, Always),
        (0x4e40, User, 0x80, Always),
        (0x4e4f, Supervisor, 0xbc, Always),
    ] {
        let (_, f) = Mc68000::decode_with_semantics(&bytes(op), &at(mode)).unwrap();
        assert_eq!(f.static_references.len(), 1, "{op:04x}");
        let r = &f.static_references[0];
        assert_eq!(r.kind, ReferenceKind::Read);
        assert_eq!(r.occurrence, occ);
        assert_eq!(
            r.target,
            Reference::Memory {
                address,
                byte_len: 4
            }
        );
    }
}
