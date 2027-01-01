//! WonderSwan shift and rotate flags. WSCpuTest 0.7.6, ROL through SHRA.
use program_analysis::{
    Definition::{Entry, Write},
    RegisterAnalysis,
    guarded::ScratchError,
};
use std::collections::BTreeSet;
use v30mz::{
    AnalysisPoint, CodeLocation,
    Flag::{AuxiliaryCarry, Carry, Overflow, Zero},
    InterruptState,
    Location::Flag,
    V30Mz, decode_bytes, verify_placed_program,
};

fn analyze(bytes: &[u8]) -> RegisterAnalysis<V30Mz> {
    let pc = CodeLocation { seg: 2, off: 0 };
    let code: Vec<_> = verify_placed_program(bytes, pc)
        .unwrap()
        .into_iter()
        .map(|p| (p.location, p.instruction))
        .collect();
    RegisterAnalysis::analyze_with_inputs(
        &code,
        AnalysisPoint::new(pc, InterruptState::Enabled),
        &[
            Flag(Carry),
            Flag(Overflow),
            Flag(Zero),
            Flag(AuxiliaryCarry),
        ],
        &[(Flag(Overflow), 0), (Flag(Zero), 1)],
    )
    .unwrap()
}

#[test]
fn clearing_carry_before_a_zero_shift_can_change_overflow() {
    // There is no demand on exit. Only the shift's own inputs matter.
    let clc = decode_bytes(&[0xf8]).unwrap().into_instruction();
    let check = |bytes: &[u8]| {
        analyze(bytes).verify_scratch_before(0, std::slice::from_ref(&clc), &[], |_, _| false)
    };
    let live = Err(ScratchError::Live(0, Flag(Carry)));
    assert_eq!(check(&[0xc0, 0xe0, 0]), live); // SHL AL,0
    assert_eq!(check(&[0xd2, 0xe0]), live); // SHL AL,CL may shift by zero
    assert_eq!(check(&[0xd0, 0xe0]), Ok(())); // SHL AL,1
    assert_eq!(check(&[0xc0, 0xe8, 0]), Ok(())); // SHR AL,0
}

#[test]
fn a_zero_shift_drops_the_old_overflow_proof_but_preserves_carry() {
    // SHL AL,0 / JO +1 / NOP / NOP. Either sign is possible.
    let a = analyze(&[0xc0, 0xe0, 0, 0x70, 1, 0x90, 0x90]);
    for flag in [Overflow, AuxiliaryCarry, Zero] {
        assert_eq!(
            a.before(1, &Flag(flag)).unwrap().definitions,
            BTreeSet::from([Write(0)])
        );
    }
    assert_eq!(
        a.before(1, &Flag(Carry)).unwrap().definitions,
        BTreeSet::from([Entry])
    );
    let g = a.guarded();
    assert_eq!(g.branch_taken(1), None);
    assert!(g.reachable(2) && g.reachable(3));
}

#[test]
fn rcl_by_cl_cannot_invalidate_an_earlier_zero_test() {
    // RCL AL,CL / JZ +1 / NOP / NOP. Z remains set for every CL.
    let a = analyze(&[0xd2, 0xd0, 0x74, 1, 0x90, 0x90]);
    let incoming = |f| a.before(1, &Flag(f)).unwrap().definitions.clone();
    assert_eq!(incoming(Carry), BTreeSet::from([Entry, Write(0)]));
    assert_eq!(incoming(Overflow), BTreeSet::from([Write(0)]));
    assert_eq!(incoming(Zero), BTreeSet::from([Entry]));
    assert_eq!(a.guarded().branch_taken(1), Some(true));
}
