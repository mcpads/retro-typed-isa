//! Two consecutive instructions preserving the profile's condition fields.
//! The wire forms are the neutral fillers from the assembly placements.
//! Check both the unconstrained entry and explicit partial bindings.
mod inputs;

use super::{Rows, operand_policy::decode};
use program_analysis::{
    RegisterAnalysis,
    guarded::{GuardedCertificate, GuardedProfile, GuardedState},
    memory::{CertificateError, Policy},
};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

fn check<S: GuardedProfile>(
    rows: &mut Rows,
    at: S::AnalysisPoint,
    next: S::CodeLocation,
    bytes: &[u8],
) where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    let code = [
        decode::<S>(at.code_location(), bytes),
        decode::<S>(next, bytes),
    ];
    let base = RegisterAnalysis::<S>::analyze(&code, at, &[]).unwrap();
    let id = S::PROFILE_ID.bytes().map(u32::from).collect::<Vec<_>>();
    verify(base, 0, &rows.expected("guard-profile", &id));
}

fn verify<S: GuardedProfile>(base: RegisterAnalysis<S>, fields: usize, expected: &[u32])
where
    S::CodeLocation: Hash,
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
{
    let g = base.guarded();
    assert_eq!(base.graph().input_index(1), Some(1), "{}", S::PROFILE_ID);
    assert_eq!(g.executes(0), Some(true), "{}", S::PROFILE_ID);
    let (observations, keys) = expected.split_at(6);
    // Build the proposed arrivals solely from the independent assignments.
    assert_eq!(keys.len() % (fields + 1), 0);
    let arrivals = keys
        .chunks_exact(fields + 1)
        .map(|row| GuardedState {
            flags: u8::try_from(row[0]).unwrap(),
            pending: None,
            values: row[1..].iter().map(|&v| Some(vec![v])).collect(),
        })
        .collect::<Vec<_>>();
    let mut proposal = GuardedCertificate {
        states: vec![arrivals; 2],
    };
    let policy = Policy::default();
    let complete = proposal.check(&base, &policy).is_ok();
    let mut solved = g.certificate();
    for point in &mut solved.states {
        point.sort_by_key(|s| s.flags);
    }
    assert_eq!(solved, proposal, "{}", S::PROFILE_ID);
    // Keep every successor while dropping a required entry. Then restore
    // it and break only the edge obligation at the second instruction.
    let last = proposal.states[0].pop().unwrap();
    assert_eq!(
        proposal.check(&base, &policy),
        Err(CertificateError::MissingEntry)
    );
    proposal.states[0].push(last);
    proposal.states[1].pop().unwrap();
    let incomplete = proposal.check(&base, &policy);
    assert_eq!(
        incomplete,
        Err(CertificateError::MissingSuccessor {
            input: 0,
            successor: 1
        })
    );
    let actual = [
        g.assignments_before(0).unwrap(),
        g.flags_before(0).unwrap().into(),
        g.assignments_before(1).unwrap(),
        g.flags_before(1).unwrap().into(),
        u32::from(complete),
        u32::from(incomplete.is_ok()),
    ];
    assert_eq!(actual, observations, "{}", S::PROFILE_ID);
}

fn mips(rows: &mut Rows) {
    use allegrex::{Allegrex, AnalysisPoint, VfpuPrefixState};
    let psp = AnalysisPoint::new(0x1000, VfpuPrefixState::inactive());
    check::<Allegrex>(rows, psp, 0x1004, &[0; 4]);
    check::<psx_r3000a::PsxR3000A>(rows, 0x1000, 0x1004, &[0; 4]);
    check::<r5900::R5900>(rows, r5900::AnalysisPoint::new(0x1000), 0x1004, &[0; 4]);
    let vr = vr4300::AnalysisPoint::new(0x1000);
    check::<vr4300::Vr4300Fr0>(rows, vr, 0x1004, &[0; 4]);
    check::<vr4300::Vr4300Fr1>(rows, vr, 0x1004, &[0; 4]);
}

fn superh(rows: &mut Rows) {
    use sh4::{AnalysisPoint, FloatBank, GeneralRegisterBank};
    check::<sh2::Sh2>(rows, 0x1000, 0x1002, &[0, 9]);
    macro_rules! fpscr {
        ($p:ty) => {
            check::<$p>(
                rows,
                AnalysisPoint::for_profile::<$p>(
                    0x1000,
                    GeneralRegisterBank::Primary,
                    FloatBank::Primary,
                ),
                0x1002,
                &[9, 0],
            );
        };
    }
    fpscr!(sh4::Sh4Pr0Sz0);
    fpscr!(sh4::Sh4Pr0Sz1);
    fpscr!(sh4::Sh4Pr1Sz0);
    fpscr!(sh4::Sh4Pr1Sz1);
}

fn arm(rows: &mut Rows) {
    use arm7tdmi::{AnalysisPoint, ProcessorMode};
    let arm = AnalysisPoint::arm(0x1000, ProcessorMode::Irq);
    let thumb = AnalysisPoint::thumb(0x1000, ProcessorMode::Irq);
    // MOV r0,r0 without S and high-register MOV r8,r8.
    check::<arm7tdmi::Arm7TdmiArm>(rows, arm, 0x1004, &[0, 0, 0xa0, 0xe1]);
    check::<arm7tdmi::Arm7TdmiThumb>(rows, thumb, 0x1002, &[0xc0, 0x46]);
    check::<arm946e_s::Arm946EsArm>(rows, arm, 0x1004, &[0, 0, 0xa0, 0xe1]);
    check::<arm946e_s::Arm946EsThumb>(rows, thumb, 0x1002, &[0xc0, 0x46]);
}

fn native(rows: &mut Rows) {
    use w65c816::{AnalysisPoint, CodeLocation, CpuMode};
    let entry = |mode| AnalysisPoint::new(CodeLocation::new(0x80, 0x1000), mode);
    let next = CodeLocation::new(0x80, 0x1001);
    check::<w65c816::W65C816M8X8>(rows, entry(CpuMode::NATIVE_M8_X8), next, &[0xea]);
    check::<w65c816::W65C816M8X16>(rows, entry(CpuMode::NATIVE_M8_X16), next, &[0xea]);
    check::<w65c816::W65C816M16X8>(rows, entry(CpuMode::NATIVE_M16_X8), next, &[0xea]);
    check::<w65c816::W65C816M16X16>(rows, entry(CpuMode::NATIVE_M16_X16), next, &[0xea]);
}

fn segmented(rows: &mut Rows) {
    use i386::{AddressSize::*, AnalysisPoint, CodeLocation, InterruptState};
    let entry =
        |size| AnalysisPoint::new(CodeLocation::new(8, 0x1000), InterruptState::Unknown, size);
    let next = CodeLocation::new(8, 0x1001);
    check::<i386::I386Code16>(rows, entry(Bits16), next, &[0x90]);
    check::<i386::I386Code32>(rows, entry(Bits32), next, &[0x90]);
    let pc = |off| v30::CodeLocation { seg: 0x1234, off };
    let at = v30::AnalysisPoint::new(pc(0x1000), v30::InterruptState::Enabled);
    check::<v30::V30>(rows, at, pc(0x1001), &[0x90]);
    check::<v30mz::V30Mz>(rows, at, pc(0x1001), &[0x90]);
}

pub(super) fn compare(rows: &mut Rows) {
    use powerpc_gekko_750cl::{AnalysisPoint, PowerPc750Cl, PowerPcGekko};
    mips(rows);
    superh(rows);
    check::<sm83::Sm83>(rows, 0x1000, 0x1001, &[0]);
    arm(rows);
    check::<huc6280::HuC6280>(
        rows,
        huc6280::AnalysisPoint::new(0x1000, huc6280::TState::Clear),
        0x1001,
        &[0xea],
    );
    let m68 = m68000::AnalysisPoint::new(
        m68000::CodeLocation::new(0x1000),
        m68000::PrivilegeMode::Supervisor,
    );
    check::<m68000::Mc68000>(rows, m68, m68000::CodeLocation::new(0x1002), &[0x4e, 0x71]);
    let ppc = AnalysisPoint::new(0x1000);
    check::<PowerPcGekko>(rows, ppc, 0x1004, &[0x60, 0, 0, 0]);
    check::<PowerPc750Cl>(rows, ppc, 0x1004, &[0x60, 0, 0, 0]);
    check::<rp2a03::Rp2A03>(rows, 0x1000, 0x1001, &[0xea]);
    check::<tlcs900h::Tlcs900H>(rows, tlcs900h::AnalysisPoint::new(0x1000), 0x1001, &[0]);
    check::<v810::V810>(rows, 0x1000, 0x1002, &[0, 0x9a]);
    native(rows);
    check::<z80::Z80>(rows, 0x1000, 0x1001, &[0]);
    segmented(rows);
    inputs::compare(rows);
}
