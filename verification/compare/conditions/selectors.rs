//! All 16 selectors, including constant predicates. MC68000 Scc uses
//! both constants directly. V810 condition 13 decodes as a NOP.
use super::flags::{C, Expected, N, V, Z, reads};
use super::placement::{decode, sequential, transfer};
use super::{PC, target};
use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};

pub(super) fn scc(cc: u8, expected: Expected) {
    use DataRegister::*;
    use m68000::{
        AnalysisPoint as At, CodeLocation, Condition::*, ConditionCode as Flag, DataRegister,
        EffectiveAddress, Instruction::SetCondition, Location, Mc68000, PrivilegeMode,
    };
    for (field, dest) in [D0, D1, D2, D3, D4, D5, D6, D7].into_iter().enumerate() {
        for mode in [
            PrivilegeMode::User,
            PrivilegeMode::Supervisor,
            PrivilegeMode::Unknown,
        ] {
            let at = |pc| At::new(CodeLocation::new(pc), mode);
            let (op, mut facts) = decode::<Mc68000>(&at(0), &[0x50 | cc, 0xc0 | field as u8]);
            let SetCondition {
                condition,
                destination: EffectiveAddress::DataRegister(decoded),
            } = op
            else {
                panic!("expected Scc Dn")
            };
            assert_eq!(decoded, dest);
            let taken = match condition {
                True => u32::MAX,
                False => 0,
                High => !(C | Z),
                LowOrSame => C | Z,
                CarryClear => !C,
                CarrySet => C,
                NotEqual => !Z,
                Equal => Z,
                OverflowClear => !V,
                OverflowSet => V,
                Plus => !N,
                Minus => N,
                GreaterOrEqual => !(N ^ V),
                LessThan => N ^ V,
                GreaterThan => !Z & !(N ^ V),
                LessOrEqual => Z | (N ^ V),
            };
            // Both outcomes replace Dn.B, including the false condition.
            let dest = LocationAccess {
                location: Location::DataRegister {
                    register: dest,
                    byte_len: 1,
                },
                kind: AccessKind::Write,
                occurrence: AccessOccurrence::Always,
            };
            assert!(facts.location_accesses.contains(&dest));
            facts.location_accesses.retain(|a| *a != dest);
            let inputs = reads(&facts.location_accesses, |loc| match loc {
                Location::ConditionCode(Flag::Overflow) => 1,
                Location::ConditionCode(Flag::Carry) => 2,
                Location::ConditionCode(Flag::Zero) => 4,
                Location::ConditionCode(Flag::Negative) => 8,
                other => panic!("unexpected Scc input {other:?}"),
            });
            expected.check("MC68000", taken, inputs);
            sequential(facts.control_flow, at(2));
        }
    }
}

pub(super) fn v810(cc: u8, expected: Expected) {
    use v810::{Condition::*, Instruction, Location, PswField as Flag, V810};
    for d in i8::MIN..=i8::MAX {
        let word = 0x8000 | (u16::from(cc) << 9) | (u16::from(d as u8) << 1);
        let (op, facts) = decode::<V810>(&PC, &word.to_le_bytes());
        let taken = match op {
            Instruction::Nop if d == 0 => 0,
            Instruction::NopWithDisplacement { halfwords } if halfwords.get() == d => 0,
            Instruction::Branch {
                condition,
                displacement,
            } if displacement == 2 * i16::from(d) => match condition {
                Overflow => V,
                CarryOrLower => C,
                ZeroOrEqual => Z,
                NotHigher => C | Z,
                Negative => N,
                Always => u32::MAX,
                LessThan => N ^ V,
                LessOrEqual => Z | (N ^ V),
                NoOverflow => !V,
                NoCarryOrNotLower => !C,
                NotZeroOrNotEqual => !Z,
                Higher => !C & !Z,
                Positive => !N,
                Never => panic!("the never condition is a NOP"),
                GreaterOrEqual => !(N ^ V),
                GreaterThan => !Z & !(N ^ V),
            },
            other => panic!("expected Bcond or NOP, got {other:?}"),
        };
        let inputs = reads(&facts.location_accesses, |loc| match loc {
            Location::Psw(Flag::Overflow) => 1,
            Location::Psw(Flag::Carry) => 2,
            Location::Psw(Flag::Zero) => 4,
            Location::Psw(Flag::Sign) => 8,
            other => panic!("unexpected V810 input {other:?}"),
        });
        expected.check("V810", taken, inputs);
        if expected.truth == 0 {
            sequential(facts.control_flow, PC + 2)
        } else {
            transfer(
                facts.control_flow,
                target(d, 0, 2),
                (expected.truth != u32::MAX).then_some(PC + 2),
                None,
                None,
            )
        }
    }
}

pub(super) fn tlcs(cc: u8, expected: Expected) {
    use tlcs900h::{
        AnalysisPoint as At, Condition::*, Instruction, Location, MainInstruction, Tlcs900H,
    };
    for d in i8::MIN..=i8::MAX {
        let at = |pc| At::with_current_bank(pc, 3);
        let (op, facts) = decode::<Tlcs900H>(&at(PC), &[0x60 | cc, d as u8]);
        let Instruction::Main(MainInstruction::JumpRelative {
            condition,
            displacement,
        }) = op
        else {
            panic!("expected JR cc,d")
        };
        assert_eq!(displacement, d);
        let taken = match condition {
            False => 0,
            LessThan => N ^ V,
            LessOrEqual => Z | (N ^ V),
            UnsignedLessOrEqual => C | Z,
            ParityEvenOrOverflow => V,
            Minus => N,
            Zero => Z,
            Carry => C,
            True => u32::MAX,
            GreaterOrEqual => !(N ^ V),
            GreaterThan => !Z & !(N ^ V),
            UnsignedGreaterThan => !C & !Z,
            ParityOddOrNoOverflow => !V,
            Plus => !N,
            NotZero => !Z,
            NotCarry => !C,
        };
        // TLCS exposes F as a whole. A constant condition needs no F read.
        let flags = reads(&facts.location_accesses, |loc| {
            assert_eq!(*loc, Location::Flags);
            1
        });
        assert_eq!(taken, expected.truth, "TLCS-900/H condition polarity");
        assert_eq!(
            flags,
            u32::from(expected.inputs != 0),
            "TLCS-900/H condition inputs"
        );
        if expected.truth == 0 {
            sequential(facts.control_flow, at(PC + 2))
        } else {
            transfer(
                facts.control_flow,
                at(target(d, 2, 1)),
                (expected.truth != u32::MAX).then_some(at(PC + 2)),
                None,
                None,
            )
        }
    }
}
