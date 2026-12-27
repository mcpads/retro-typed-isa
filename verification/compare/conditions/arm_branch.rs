//! ARM DDI 0100I. Check both profiles through their own byte entry
//! points. CLZ also exercises the ARMv5-specific predicate path.
use super::flags::{Expected, reads};
use super::placement::{decode, transfer};
use super::{PC, Rows, arm::taken, arm_banks, target};
use arm7tdmi::{
    AnalysisPoint as At, Arm7TdmiArm, Arm7TdmiThumb, ArmInstruction, Condition, Flag,
    InstructionSemantics, Location, ProcessorMode, ThumbInstruction,
};
use arm946e_s::{Arm946EsArm, Arm946EsThumb, ArmInstruction as Arm9, ThumbInstruction as Thumb9};
use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};

fn truth(cc: Condition) -> u32 {
    (0..32).fold(0, |mask, i| mask | (u32::from(taken(cc, i & 15)) << i))
}

fn inputs(accesses: &[LocationAccess<Location>]) -> u32 {
    reads(accesses, |loc| match loc {
        Location::Flag(Flag::Overflow) => 1,
        Location::Flag(Flag::Carry) => 2,
        Location::Flag(Flag::Zero) => 4,
        Location::Flag(Flag::Negative) => 8,
        other => panic!("unexpected condition input {other:?}"),
    })
}

const MODE: ProcessorMode = ProcessorMode::Irq;

fn branch(expected: Expected, op: ArmInstruction, facts: InstructionSemantics) {
    let ArmInstruction::Branch {
        condition,
        link: false,
        displacement: 4,
    } = op
    else {
        panic!("expected ARM B +4, got {op:?}");
    };
    expected.check("ARM B", truth(condition), inputs(&facts.location_accesses));
    let next = (expected.truth != u32::MAX).then_some(At::arm(4, MODE));
    transfer(facts.control_flow, At::arm(12, MODE), next, None, None);
}

fn thumb(d: i8, expected: Expected, op: ThumbInstruction, facts: InstructionSemantics) {
    let ThumbInstruction::ConditionalBranch {
        condition,
        displacement,
    } = op
    else {
        panic!("expected Thumb B, got {op:?}");
    };
    assert_eq!(displacement, 2 * i16::from(d));
    expected.check(
        "Thumb B",
        truth(condition),
        inputs(&facts.location_accesses),
    );
    transfer(
        facts.control_flow,
        At::thumb(target(d, 4, 2), MODE),
        Some(At::thumb(PC + 2, MODE)),
        None,
        None,
    );
}

fn clz(file: &arm_banks::File, field: u8, d: u8, m: u8, expected: Expected) {
    let at = At::arm(0, file.mode);
    let raw = (u32::from(field) << 28) | 0x016f_0f10 | (u32::from(d) << 12) | u32::from(m);
    let (op, mut facts) = decode::<Arm946EsArm>(&at, &raw.to_le_bytes());
    let Arm9::CountLeadingZeros {
        condition,
        destination,
        source,
    } = op
    else {
        panic!("expected CLZ r{d},r{m}");
    };
    assert_eq!((destination.index(), source.index()), (d, m));
    // Testing a flag is unconditional. Only an executing CLZ consumes
    // Rm and defines Rd.
    let occurrence = if expected.truth == u32::MAX {
        AccessOccurrence::Always
    } else {
        AccessOccurrence::Conditional
    };
    for (r, kind) in [(m, AccessKind::Read), (d, AccessKind::Write)] {
        let access = LocationAccess {
            location: file.regs[usize::from(r)],
            kind,
            occurrence,
        };
        assert!(facts.location_accesses.contains(&access), "CLZ {access:?}");
        facts.location_accesses.retain(|x| *x != access);
    }
    expected.check(
        "ARM946E-S CLZ",
        truth(condition),
        inputs(&facts.location_accesses),
    );
}

pub(super) fn compare(rows: &mut Rows) {
    let files = arm_banks::compare(rows);
    for cc in 0..15 {
        let expected = Expected::read(rows, "arm-branch", cc);
        let bytes = ((u32::from(cc) << 28) | 0x0a00_0001).to_le_bytes();
        let at = At::arm(0, MODE);
        let (op, facts) = decode::<Arm7TdmiArm>(&at, &bytes);
        branch(expected, op, facts);
        let (op, facts) = decode::<Arm946EsArm>(&at, &bytes);
        let Arm9::Armv4T(op) = op else {
            panic!("expected ARMv4T B")
        };
        branch(expected, op, facts);
        for d in 0..15 {
            for m in 0..15 {
                for file in &files {
                    clz(file, cc, d, m, expected);
                }
            }
        }
        if cc < 14 {
            for d in i8::MIN..=i8::MAX {
                let bytes = [d as u8, 0xd0 | cc];
                let at = At::thumb(PC, MODE);
                let (op, facts) = decode::<Arm7TdmiThumb>(&at, &bytes);
                thumb(d, expected, op, facts);
                let (op, facts) = decode::<Arm946EsThumb>(&at, &bytes);
                let Thumb9::Armv4T(op) = op else {
                    panic!("expected Thumb conditional B")
                };
                thumb(d, expected, op, facts);
            }
        }
    }
}
