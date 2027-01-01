//! Pin each permitted flag independently and two nonadjacent flags in
//! combination. Every other flag remains unconstrained on entry.
use super::{GuardedProfile, LocatedPoint, RegisterAnalysis, Rows, decode, verify};
use program_analysis::AnalysisError;
use std::hash::Hash;

fn bindings<S: GuardedProfile>(
    rows: &mut Rows,
    at: S::AnalysisPoint,
    next: S::CodeLocation,
    bytes: &[u8],
    fields: &[(u32, S::Location)],
) where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    let code = [
        decode::<S>(at.code_location(), bytes),
        decode::<S>(next, bytes),
    ];
    let locations: Vec<_> = fields.iter().map(|(_, l)| l.clone()).collect();
    let analyze = |inputs: &[(S::Location, u32)]| {
        RegisterAnalysis::<S>::analyze_with_inputs(&code, at.clone(), &locations, inputs)
    };
    let mut offer = |constraints: &[(usize, u32)]| {
        let mut id = S::PROFILE_ID.bytes().map(u32::from).collect::<Vec<_>>();
        let mut inputs = Vec::new();
        for &(i, v) in constraints {
            id.extend([fields[i].0, v]);
            inputs.push((locations[i].clone(), v));
        }
        let base = analyze(&inputs).unwrap();
        verify(base, fields.len(), &rows.expected("guard-input", &id));
    };
    for (i, l) in locations.iter().enumerate() {
        // An invalid contract must fail before it can erase every path.
        assert!(matches!(
            analyze(&[(l.clone(), 2)]),
            Err(AnalysisError::Input(0))
        ));
        offer(&[(i, 0)]);
        offer(&[(i, 1)]);
    }
    if fields.len() > 1 {
        let last = fields.len() - 1;
        offer(&[(0, 0), (last, 1)]);
        offer(&[(0, 1), (last, 0)]);
    }
}

pub(super) fn compare(rows: &mut Rows) {
    use powerpc_gekko_750cl::{
        AnalysisPoint, ConditionRegisterBit, Location::ConditionBit, PowerPc750Cl, PowerPcGekko,
    };
    use tlcs900h::Location as T;
    use v810::{Location::Psw, PswField as F};
    bindings::<tlcs900h::Tlcs900H>(
        rows,
        tlcs900h::AnalysisPoint::new(0x1000),
        0x1001,
        &[0],
        &[
            (8, T::SignFlag),
            (4, T::ZeroFlag),
            (2, T::CarryFlag),
            (1, T::ParityOverflowFlag),
        ],
    );
    let cr = |n| ConditionBit(ConditionRegisterBit::new(n).unwrap());
    let cr0 = [(8, cr(0)), (4, cr(1)), (2, cr(2)), (1, cr(3))];
    let at = AnalysisPoint::new(0x1000);
    let nop = [0x60, 0, 0, 0];
    bindings::<PowerPcGekko>(rows, at, 0x1004, &nop, &cr0);
    bindings::<PowerPc750Cl>(rows, at, 0x1004, &nop, &cr0);
    let psw = [
        (8, Psw(F::Sign)),
        (4, Psw(F::Zero)),
        (2, Psw(F::Carry)),
        (1, Psw(F::Overflow)),
    ];
    bindings::<v810::V810>(rows, 0x1000, 0x1002, &[0, 0x9a], &psw);
    segmented(rows);
}

fn segmented(rows: &mut Rows) {
    use i386::{
        AddressSize::*, AnalysisPoint, CodeLocation, Flag as I, I386Code16, I386Code32,
        InterruptState, Location::Flag as Intel,
    };
    use v30::{Flag as V, Location::Flag as Nec};
    let flags = [
        (16, Intel(I::Parity)),
        (8, Intel(I::Sign)),
        (4, Intel(I::Zero)),
        (2, Intel(I::Carry)),
        (1, Intel(I::Overflow)),
    ];
    let entry =
        |size| AnalysisPoint::new(CodeLocation::new(8, 0x1000), InterruptState::Unknown, size);
    let next = CodeLocation::new(8, 0x1001);
    bindings::<I386Code16>(rows, entry(Bits16), next, &[0x90], &flags);
    bindings::<I386Code32>(rows, entry(Bits32), next, &[0x90], &flags);

    let flags = [
        (16, Nec(V::Parity)),
        (8, Nec(V::Sign)),
        (4, Nec(V::Zero)),
        (2, Nec(V::Carry)),
        (1, Nec(V::Overflow)),
    ];
    let pc = |off| v30::CodeLocation { seg: 0x1234, off };
    let at = v30::AnalysisPoint::new(pc(0x1000), v30::InterruptState::Enabled);
    bindings::<v30::V30>(rows, at, pc(0x1001), &[0x90], &flags);
    bindings::<v30mz::V30Mz>(rows, at, pc(0x1001), &[0x90], &flags);
}
