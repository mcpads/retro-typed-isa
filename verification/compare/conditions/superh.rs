//! SH-2 §6, SH-4 §9. Only T controls the branch. Bit 10 of the
//! instruction selects whether it has a delay slot.
use super::flags::{Expected, V as T, reads};
use super::placement::{decode, transfer};
use super::{PC, Rows, target};
use sh4::{AnalysisPoint as At, FloatBank, GeneralRegisterBank as Bank, Sh4Profile};
use typed_isa_core::StaticSemantics;

macro_rules! check {
    ($isa:ident, $d:expr,$op:expr, $accesses:expr, $expected:expr) => {{
        use $isa::{Instruction::*, Location, SrField};
        let taken = match $op {
            Bt { disp } | Bts { disp } if disp == $d => T,
            Bf { disp } | Bfs { disp } if disp == $d => !T,
            op => panic!("expected a T branch, got {op:?}"),
        };
        let inputs = reads($accesses, |loc| match loc {
            Location::SrField(SrField::T) => 1,
            other => panic!("unexpected T input {other:?}"),
        });
        $expected.check(stringify!($isa), taken, inputs);
    }};
}

fn sh4_branch<Cpu>(d: i8, raw: u16, expected: Expected, delayed: bool)
where
    Cpu: Sh4Profile
        + StaticSemantics<CodeLocation = u32, AnalysisPoint = At, Location = sh4::Location>,
{
    let at = |pc| At::for_profile::<Cpu>(pc, Bank::Primary, FloatBank::Primary);
    let (op, facts) = decode::<Cpu>(&at(PC), &raw.to_le_bytes());
    check!(sh4, d, op, &facts.location_accesses, expected);
    let post = |pc| {
        if delayed {
            At {
                fpscr: None,
                float_bank: FloatBank::Unknown,
                ..at(pc)
            }
        } else {
            at(pc)
        }
    };
    transfer(
        facts.control_flow,
        post(target(d, 4, 2)),
        Some(post(PC + if delayed { 4 } else { 2 })),
        None,
        delayed.then(|| at(PC + 2)),
    );
}

pub(super) fn compare(rows: &mut Rows) {
    for code in [0x89, 0x8b, 0x8d, 0x8f] {
        let expected = Expected::read(rows, "superh", code);
        let delayed = code & 4 != 0;
        for d in i8::MIN..=i8::MAX {
            let raw = u16::from_be_bytes([code, d as u8]);
            let (op, facts) = decode::<sh2::Sh2>(&PC, &raw.to_be_bytes());
            check!(sh2, d, op, &facts.location_accesses, expected);
            transfer(
                facts.control_flow,
                target(d, 4, 2),
                Some(PC + if delayed { 4 } else { 2 }),
                None,
                delayed.then_some(PC + 2),
            );
            sh4_branch::<sh4::Sh4Pr0Sz0>(d, raw, expected, delayed);
            sh4_branch::<sh4::Sh4Pr0Sz1>(d, raw, expected, delayed);
            sh4_branch::<sh4::Sh4Pr1Sz0>(d, raw, expected, delayed);
            sh4_branch::<sh4::Sh4Pr1Sz1>(d, raw, expected, delayed);
        }
    }
}
