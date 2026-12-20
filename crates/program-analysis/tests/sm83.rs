use program_analysis::{AnalysisError, Definition::*, RegisterAnalysis};
use sm83::{
    AluOperation, ByteOperand as Op, ByteRegister::*, Condition, IndirectAddress, Instruction::*,
    Location::*, MemoryAddress, Register16::*, RestartVector, Sm83, StackRegister,
};
use std::collections::BTreeSet;

type Facts = RegisterAnalysis<Sm83>;

#[test]
fn restart_arguments_are_visible_before_the_link_but_not_propagated_past_it() {
    let code = [
        (0x4100, Load16Immediate(Sp, 1)),
        (0x4103, Load16Immediate(Hl, 0x45ff)),
        (0x4106, Increment16(Hl)),
        (0x4107, Load8Immediate(Op::B, 0xfe)),
        (0x4109, Load8(Op::A, Op::B)),
        (0x410a, Push(StackRegister::Hl)),
        (0x410b, Restart(RestartVector::H00)),
        (0x410c, Pop(StackRegister::Hl)),
    ];
    let locs = [
        Register(A),
        Register(B),
        Register(H),
        Register(L),
        StackPointer,
    ];
    let f = Facts::analyze(&code, 0x4100, &locs).unwrap();
    assert_eq!(f.pair_before(6, Hl), Some(0x4600));
    assert_eq!(f.pair_before(6, Sp), Some(0xffff));
    assert_eq!(f.before(6, &Register(A)).unwrap().constant, Some(0xfe));
    assert_eq!(f.uses(Write(2), &Register(H)), Some(vec![5]));
    assert_eq!(f.graph().opaque_exits().collect::<Vec<_>>(), [6]);
    assert_eq!(f.pair_before(7, Hl), None);
    let missing_low = Facts::analyze(&code, 0x4100, &locs[..3]).unwrap();
    assert_eq!(missing_low.pair_before(6, Hl), None);
    assert!(matches!(
        Facts::analyze(&code, 0x4100, &[Memory(MemoryAddress::Stack)]),
        Err(AnalysisError::Register(0))
    ));
}

#[test]
fn a_conflicting_half_at_a_join_loses_the_pair_even_when_the_other_half_survives() {
    for last in [0x34, 0x35] {
        let code = [
            (0x100, Load16Immediate(De, 0x1234)),
            (0x103, JumpRelativeIf(Condition::Nz, 2)),
            (0x105, Load8Immediate(Op::E, last)),
            (0x107, Nop),
        ];
        let f = Facts::analyze(&code, 0x100, &[Register(D), Register(E)]).unwrap();
        let join = (0..4)
            .find(|&n| f.graph().input_index(n) == Some(3))
            .unwrap();
        assert_eq!(f.before(join, &Register(D)).unwrap().constant, Some(0x12));
        assert_eq!(f.pair_before(join, De), (last == 0x34).then_some(0x1234));
        let writes = &f.before(join, &Register(E)).unwrap().definitions;
        assert_eq!(writes.len(), 2);
        assert!(writes.contains(&Write(0)));
    }
}

#[test]
fn indirect_load_is_unknown_and_post_increment_wraps_only_hl() {
    let code = [
        (0, Load16Immediate(Hl, 0xffff)),
        (3, Load8Immediate(Op::A, 9)),
        (5, LoadAFromIndirect(IndirectAddress::HlIncrement)),
        (6, Alu8(AluOperation::Xor, Op::A)),
        (7, Decrement8(Op::A)),
        (8, Pop(StackRegister::Hl)),
        (9, JumpHl),
    ];
    let f = Facts::analyze(&code, 0, &[Register(A), Register(H), Register(L)]).unwrap();
    assert_eq!(f.pair_before(3, Hl), Some(0));
    assert_eq!(f.before(3, &Register(A)).unwrap().constant, None);
    assert_eq!(f.before(4, &Register(A)).unwrap().constant, Some(0));
    assert_eq!(f.before(5, &Register(A)).unwrap().constant, Some(0xff));
    assert_eq!(f.pair_before(6, Hl), None);
    assert_eq!(
        f.before(6, &Register(H)).unwrap().definitions,
        BTreeSet::from([Write(5)])
    );
}

#[test]
fn pair_arithmetic_and_byte_overwrites_use_the_previous_state() {
    let code = [
        (0, Load16Immediate(Sp, 0)),
        (3, LoadHlFromSpPlus(-1)),
        (5, Load16Immediate(Bc, 2)),
        (8, AddHl(Bc)),
        (9, Load8Immediate(Op::H, 0xa5)),
        (11, LoadSpFromHl),
        (12, AddSp(-2)),
        (14, Nop),
    ];
    let f = Facts::analyze(
        &code,
        0,
        &[
            Register(H),
            Register(L),
            Register(B),
            Register(C),
            StackPointer,
        ],
    )
    .unwrap();
    assert_eq!(f.pair_before(2, Hl), Some(0xffff));
    assert_eq!(f.pair_before(4, Hl), Some(1));
    assert_eq!(f.pair_before(5, Hl), Some(0xa501));
    assert_eq!(f.pair_before(7, Sp), Some(0xa4ff));
}

#[test]
fn memory_operands_are_resolved_at_the_access_and_unknowns_stay_visible() {
    use MemoryAddress::{Direct, RegisterIndirect, Stack};
    use sm83::{BitIndex, RotateShiftOperation, StatusLocation};
    use typed_isa_core::AccessKind::{Read, Write};
    let code = [
        (0, Load16Immediate(Hl, 0xffff)),
        (3, LoadIndirectFromA(IndirectAddress::HlIncrement)),
        (4, SetBit(BitIndex::B3, Op::IndirectHl)),
        (6, Load8Immediate(Op::C, 0x7f)),
        (8, SetCarryFlag),
        (9, RotateShift(RotateShiftOperation::Rl, Op::C)),
        (11, LoadHighAddressCFromA),
        (12, LoadAddressFromSp(0xffff)),
        (15, Pop(StackRegister::Hl)),
        (16, Load8(Op::IndirectHl, Op::A)),
    ];
    let f = Facts::analyze(
        &code,
        0,
        &[
            Register(H),
            Register(L),
            Register(C),
            Status(StatusLocation::Carry),
        ],
    )
    .unwrap();
    let bytes = |i| {
        f.memory_accesses(i)
            .unwrap()
            .map(|a| (a.location, a.kind))
            .collect::<Vec<_>>()
    };
    assert!(bytes(0).is_empty());
    assert_eq!(bytes(1), [(Direct(0xffff), Write)]);
    assert_eq!(bytes(2), [(Direct(0), Read), (Direct(0), Write)]);
    assert_eq!(bytes(6), [(Direct(0xffff), Write)]);
    assert_eq!(bytes(7), [(Direct(0xffff), Write), (Direct(0), Write)]);
    assert_eq!(bytes(8), [(Stack, Read), (Stack, Read)]);
    assert_eq!(bytes(9), [(RegisterIndirect(Hl), Write)]);
    assert!(f.memory_accesses(10).is_none());
    let unknown_carry = Facts::analyze(&code, 0, &[Register(C)]).unwrap();
    assert_eq!(
        unknown_carry
            .memory_accesses(6)
            .unwrap()
            .next()
            .unwrap()
            .location,
        MemoryAddress::HighPageC
    );
}

#[test]
fn divergent_pointer_bytes_stay_symbolic_even_with_a_shared_high_byte() {
    let code = [
        (0, Load16Immediate(De, 0x7fff)),
        (3, JumpRelativeIf(Condition::Z, 2)),
        (5, Load8Immediate(Op::E, 0xfe)),
        (7, LoadIndirectFromA(IndirectAddress::De)),
    ];
    let f = Facts::analyze(&code, 0, &[Register(D), Register(E)]).unwrap();
    let index = f
        .graph()
        .facts()
        .instructions()
        .iter()
        .position(|i| i.point == 7)
        .unwrap();
    assert_eq!(
        f.memory_accesses(index).unwrap().next().unwrap().location,
        MemoryAddress::RegisterIndirect(De)
    );
}

#[test]
fn invalid_memory_to_memory_load_cannot_seed_a_register_graph() {
    assert!(Facts::analyze(&[(0, Load8(Op::IndirectHl, Op::IndirectHl))], 0, &[]).is_err());
}
