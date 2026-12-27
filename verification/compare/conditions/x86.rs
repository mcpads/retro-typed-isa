//! All short Jcc selectors. NEC and Intel expose different names for
//! the same tests. A zero result or signed less-than is sufficient for LE.
use super::flags::{C, Expected, N, P, V, Z, reads};
use super::placement::{decode, transfer};
use super::{PC, target};

macro_rules! flags {
    ($cpu:ident, $locations:expr) => {{
        use $cpu::{Flag, Location};
        reads($locations, |loc| match loc {
            Location::Flag(Flag::Overflow) => 1,
            Location::Flag(Flag::Carry) => 2,
            Location::Flag(Flag::Zero) => 4,
            Location::Flag(Flag::Sign) => 8,
            Location::Flag(Flag::Parity) => 16,
            other => panic!("unexpected Jcc input {other:?}"),
        })
    }};
}

fn nec(
    profile: &str,
    d: i8,
    expected: Expected,
    op: v30::Instruction,
    facts: v30::InstructionSemantics,
) {
    use v30::{Condition as Cond, Instruction::Jcc};
    let Jcc {
        cond,
        target: offset,
    } = op
    else {
        panic!("expected short NEC branch")
    };
    assert_eq!(offset, d);
    let taken = match cond {
        Cond::O => V,
        Cond::No => !V,
        Cond::B => C,
        Cond::Nb => !C,
        Cond::E => Z,
        Cond::Ne => !Z,
        Cond::Be => C | Z,
        Cond::A => !C & !Z,
        Cond::S => N,
        Cond::Ns => !N,
        Cond::P => P,
        Cond::Np => !P,
        Cond::L => N ^ V,
        Cond::Ge => !(N ^ V),
        Cond::Le => Z | (N ^ V),
        Cond::G => !Z & !(N ^ V),
        Cond::Cxz => panic!("JCXZ has a separate opcode"),
    };
    expected.check(profile, taken, flags!(v30, &facts.location_accesses));
    transfer(
        facts.control_flow,
        point(target(d, 2, 1) as u16),
        Some(point(PC as u16 + 2)),
        None,
        None,
    );
}

fn point(off: u16) -> v30::AnalysisPoint {
    v30::AnalysisPoint::new(
        v30::CodeLocation { seg: 0x1234, off },
        v30::InterruptState::Enabled,
    )
}

fn intel(d: i8, expected: Expected, bytes: &[u8]) {
    use i386::{
        AddressSize, AnalysisPoint as At, CodeLocation, Condition::*, I386Code16, I386Code32,
        InterruptState, Operation,
    };
    for stack in [AddressSize::Bits16, AddressSize::Bits32] {
        let point = |off| {
            At::new(
                CodeLocation::new(0x1234, off),
                InterruptState::Enabled,
                stack,
            )
        };
        for (op, facts) in [
            decode::<I386Code16>(&point(PC), bytes),
            decode::<I386Code32>(&point(PC), bytes),
        ] {
            let Operation::ConditionalJump(cc) = op.operation() else {
                panic!("expected short Jcc")
            };
            assert_eq!(
                op.operands(),
                &[i386::Operand::Relative(i386::RelativeDisplacement::Byte(d))]
            );
            let taken = match cc {
                Overflow => V,
                NotOverflow => !V,
                Below => C,
                NotBelow => !C,
                Equal => Z,
                NotEqual => !Z,
                BelowOrEqual => C | Z,
                Above => !C & !Z,
                Sign => N,
                NotSign => !N,
                Parity => P,
                NotParity => !P,
                Less => N ^ V,
                GreaterOrEqual => !(N ^ V),
                LessOrEqual => Z | (N ^ V),
                Greater => !Z & !(N ^ V),
            };
            expected.check("80386", taken, flags!(i386, &facts.location_accesses));
            transfer(
                facts.control_flow,
                point(target(d, 2, 1)),
                Some(point(PC + 2)),
                None,
                None,
            );
        }
    }
}

pub(super) fn check(cc: u8, expected: Expected) {
    for d in i8::MIN..=i8::MAX {
        let bytes = [0x70 | cc, d as u8];
        let (op, facts) = decode::<v30::V30>(&point(PC as u16), &bytes);
        nec("V30", d, expected, op, facts);
        let (op, facts) = decode::<v30mz::V30Mz>(&point(PC as u16), &bytes);
        nec("V30MZ", d, expected, op.into_v_series(), facts);
        intel(d, expected, &bytes);
    }
}
