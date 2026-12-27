//! IBM BC, pre-V2.00 BO table. Operand fields are exact even for an
//! ignored bit. A count test reads and decrements CTR unconditionally.
use super::Rows;
use super::flags::Expected;
use super::placement::transfer;
use powerpc_gekko_750cl::{
    AnalysisPoint as At, BranchOptions, ConditionRegisterBit, Instruction, InstructionForm,
    InstructionModifiers, Location, Operand, SpecialPurposeRegister as Spr,
};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn branch(bo: u8, bi: u8, absolute: bool, link: bool, expected: Expected) {
    let raw = 0x4000_0008
        | (u32::from(bo) << 21)
        | (u32::from(bi) << 16)
        | (u32::from(absolute) << 1)
        | u32::from(link);
    let dest = if absolute { 8 } else { 0x1008 };
    let bit = ConditionRegisterBit::new(bi).unwrap();
    let op = Instruction::with_modifiers(
        InstructionForm::Bc,
        InstructionModifiers {
            absolute,
            link,
            ..Default::default()
        },
        [
            Operand::BranchOptions(BranchOptions::new(bo).unwrap()),
            Operand::ConditionRegisterBit(bit),
            Operand::BranchTarget(dest),
        ],
    )
    .unwrap();
    let next = At::new(0x1004);
    for (profile, facts) in super::power_words::check(0x1000, raw, op) {
        let mut inputs = 0;
        let mut count = false;
        let mut save = false;
        for a in facts.location_accesses {
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            match (a.location, a.kind) {
                (Location::ConditionBit(i), AccessKind::Read) if i == bit => inputs |= 1,
                (Location::SpecialPurposeRegister(Spr::Count), AccessKind::Read) => inputs |= 2,
                (Location::SpecialPurposeRegister(Spr::Count), AccessKind::Write) => count = true,
                (Location::SpecialPurposeRegister(Spr::Link), AccessKind::Write) => save = true,
                other => panic!("unexpected BC access {other:?}"),
            }
        }
        assert_eq!(
            inputs, expected.inputs,
            "{profile} BC condition inputs BO={bo} BI={bi}"
        );
        assert_eq!(
            count,
            expected.inputs & 2 != 0,
            "{profile} BC decrement BO={bo}"
        );
        assert_eq!(save, link, "{profile} BC link write");
        transfer(
            facts.control_flow,
            At::new(dest),
            (expected.truth != u32::MAX).then_some(next),
            link.then_some(next),
            None,
        );
    }
}

// Motorola MPCFPE32B table 4-20. Bit positions in a nibble are the
// observations (CR, CTR after decrement is zero) = 00, 10, 01, 11.
// The static facts reveal the required inputs but cannot distinguish
// opposite tests of the same bit. Check the incoming table separately.
fn decisions(bo: u8) -> u32 {
    let nibble = match bo {
        0..=1 => 0b0001,
        2..=3 => 0b0100,
        4..=7 => 0b0101,
        8..=9 => 0b0010,
        10..=11 => 0b1000,
        12..=15 => 0b1010,
        16..=17 | 24..=25 => 0b0011,
        18..=19 | 26..=27 => 0b1100,
        20..=23 | 28..=31 => 0b1111,
        _ => unreachable!(),
    };
    nibble * 0x1111_1111
}

pub(super) fn compare(rows: &mut Rows) {
    for bo in 0..32 {
        let expected = Expected::read(rows, "power", bo);
        assert_eq!(expected.truth, decisions(bo), "PowerPC decision BO={bo}");
        for bi in 0..32 {
            for absolute in [false, true] {
                for link in [false, true] {
                    branch(bo, bi, absolute, link, expected);
                }
            }
        }
    }
}
