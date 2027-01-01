//! The top element in a proposed table permits unknown words. A finite
//! offer must fit the actual tracked view, including every extra member.
#![cfg(any(
    feature = "sm83-core",
    feature = "rp2a03",
    feature = "allegrex-core",
    feature = "psx-r3000a-core",
    feature = "m68000-core"
))]
use program_analysis::{
    RegisterAnalysis,
    guarded::GuardedProfile,
    memory::{CertificateError, Policy},
};
use typed_isa_core::LocatedPoint;

fn reject_extra<S: GuardedProfile>(a: RegisterAnalysis<S>, bad: u32)
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: std::hash::Hash,
{
    let mut cert = a.guarded().certificate();
    let p = Policy::default();
    cert.check(&a, &p).unwrap();
    let values = cert.states[0][0].values[0].get_or_insert_with(Vec::new);
    values.push(bad);
    assert_eq!(
        cert.check(&a, &p),
        Err(CertificateError::InvalidState { input: 0, state: 0 })
    );
}

#[cfg(feature = "m68000-core")]
#[test]
fn word_views_cannot_offer_a_longword() {
    use m68000::{
        AnalysisPoint, CodeLocation, DataRegister::D0, Instruction::Nop, Location::DataRegister,
        Mc68000, PrivilegeMode::Supervisor,
    };
    let pc = CodeLocation::new(0x1000);
    let at = AnalysisPoint::new(pc, Supervisor);
    for (byte_len, bad) in [(1, 0x100), (2, 0x10000)] {
        let l = DataRegister {
            register: D0,
            byte_len,
        };
        reject_extra(
            RegisterAnalysis::<Mc68000>::analyze(&[(pc, Nop)], at, &[l]).unwrap(),
            bad,
        );
    }
}

#[cfg(feature = "rp2a03")]
#[test]
fn a_wide_stack_index_is_not_a_byte() {
    use rp2a03::{Location::Register, RegisterLocation::StackPointer, Rp2A03, decode_bytes};
    let s = Register(StackPointer);
    reject_extra(
        RegisterAnalysis::<Rp2A03>::analyze_with_inputs(
            &[(0, decode_bytes(&[0xea]).unwrap())],
            0,
            &[s],
            &[(s, 0xff)],
        )
        .unwrap(),
        0x100,
    );
}

#[cfg(feature = "sm83-core")]
#[test]
fn sm83_stack_and_general_register_widths_differ() {
    use sm83::{
        ByteRegister::A,
        Instruction::Nop,
        Location::{Register, StackPointer},
        Sm83,
    };
    for (l, bad) in [(Register(A), 256), (StackPointer, 65536)] {
        reject_extra(
            RegisterAnalysis::<Sm83>::analyze_with_inputs(&[(0, Nop)], 0, &[l], &[(l, bad - 1)])
                .unwrap(),
            bad,
        );
    }
}

#[cfg(feature = "psx-r3000a-core")]
#[test]
fn psx_zero_only_denotes_zero() {
    use psx_r3000a::{Instruction, Location::Gpr, PsxR3000A, Register};
    reject_extra(
        RegisterAnalysis::<PsxR3000A>::analyze(
            &[(0, Instruction::nop())],
            0,
            &[Gpr(Register::ZERO)],
        )
        .unwrap(),
        1,
    );
}

#[cfg(feature = "allegrex-core")]
#[test]
fn allegrex_zero_only_denotes_zero() {
    use allegrex::{
        Allegrex, AnalysisPoint, GeneralRegister as R, Instruction::Nop,
        Location::GeneralRegister as G, VfpuPrefixState,
    };
    reject_extra(
        RegisterAnalysis::<Allegrex>::analyze(
            &[(0, Nop)],
            AnalysisPoint::new(0, VfpuPrefixState::inactive()),
            &[G(R::ZERO)],
        )
        .unwrap(),
        1,
    );
}
