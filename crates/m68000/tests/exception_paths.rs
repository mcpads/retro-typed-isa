//! Motorola MC68000UM §§6.2.3–4 and 6.3.5–7. M68000PRM, CHK,
//! DIVS and DIVU (word divisor). Undefined flags invalidate prior facts.
use m68000::{
    AnalysisPoint, CodeLocation, ConditionCode as Flag, InstructionSemantics, Location as L,
    Mc68000, PrivilegeMode,
};
use typed_isa_core::{
    AccessKind::Write,
    AccessOccurrence::{self, Always, Conditional},
    ControlAction as A, ControlBoundary as B, StaticSemantics,
};

fn at(pc: u32) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(pc), PrivilegeMode::Supervisor)
}
fn facts(op: u16, w: u16) -> InstructionSemantics {
    Mc68000::decode_with_semantics(&[op.to_be_bytes(), w.to_be_bytes()].concat(), &at(0x2000))
        .unwrap()
        .1
}

fn exception(f: &InstructionSemantics, expected: Option<AccessOccurrence>) {
    assert_eq!(
        matches!(f.control_flow.action, A::Boundary(B::Trap { .. })),
        expected.is_some()
    );
    assert_eq!(
        f.control_flow.fallthrough,
        (expected != Some(Always)).then_some(at(0x2004))
    );
    let memory: Vec<_> = f
        .location_accesses
        .iter()
        .filter(|a| matches!(a.location, L::Memory(_)))
        .map(|a| a.occurrence)
        .collect();
    assert_eq!(memory, expected.map_or_else(Vec::new, |o| vec![o, o]));
    let refs: Vec<_> = f.static_references.iter().map(|r| r.occurrence).collect();
    assert_eq!(refs, expected.into_iter().collect::<Vec<_>>());
}

#[test]
fn division_with_an_immediate_divisor_has_a_known_zero_test() {
    for op in [0x80fc, 0x81fc] {
        for divisor in [0, 1, 0x7fff, 0x8000, 0xffff] {
            let f = facts(op, divisor);
            exception(&f, (divisor == 0).then_some(Always));
            // For every nonzero 16-bit divisor some 32-bit dividends
            // overflow a 16-bit quotient. Overflow preserves Dn.
            let dest = f
                .location_accesses
                .iter()
                .find(|a| matches!(a.location, L::DataRegister { .. }) && a.kind == Write);
            assert_eq!(
                dest.map(|a| a.occurrence),
                (divisor != 0).then_some(Conditional)
            );
        }
    }
}

#[test]
fn negative_upper_bound_traps_for_every_signed_input() {
    for (upper, occurrence) in [
        (0x8000, Always),
        (0xffff, Always),
        (0, Conditional),
        (0x7fff, Conditional),
    ] {
        let f = facts(0x41bc, upper);
        exception(&f, Some(occurrence));
        for flag in [Flag::Negative, Flag::Zero, Flag::Overflow, Flag::Carry] {
            assert!(
                f.location_accesses
                    .iter()
                    .any(|a| a.location == L::ConditionCode(flag)
                        && a.kind == Write
                        && a.occurrence == Always)
            );
        }
    }
}

#[test]
fn illegal_saves_the_faulting_pc_and_trap_saves_the_following_pc() {
    for (op, pc) in [(0x4afc, 0x2000), (0x4e40, 0x2002)] {
        let A::Boundary(B::Trap { resume, .. }) = facts(op, 0).control_flow.action else {
            panic!()
        };
        assert_eq!(resume, Some(at(pc)));
    }
}
