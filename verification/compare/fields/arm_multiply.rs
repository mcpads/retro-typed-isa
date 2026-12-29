//! ARM DDI 0406C.d A8.8.115 T1 and A1. Check the same two registers
//! as a Thumb pair, an ARM expansion, and a square with a separate result.
use super::Rows;
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, Arm7TdmiThumb, ArmInstruction as Arm, Condition, Location,
    LowRegister, ProcessorMode::User, Register, ShiftKind, ThumbAluOperation,
    ThumbInstruction as Thumb,
};
use arm946e_s::{Arm946EsArm, Arm946EsThumb, ArmInstruction as Arm5, ThumbInstruction as Thumb5};
use typed_isa_core::StaticSemantics;

#[path = "../../pair.rs"]
mod pair;

fn check<
    S: StaticSemantics<CodeLocation = u32, AnalysisPoint = AnalysisPoint, Location = Location>,
>(
    point: AnalysisPoint,
    raw: &[u8],
    op: S::Instruction,
    valid: bool,
    reads: &[LowRegister],
    write: LowRegister,
) {
    let facts = S::semantics(&op, &point);
    assert_eq!(facts.is_ok(), valid, "{op:?}");
    if valid {
        let facts = facts.unwrap();
        for i in 0..15 {
            let r = Register::new(i).unwrap();
            let l = Location::Register(point.register_location(r));
            assert_eq!(
                (facts.may_read::<S>(&l), facts.may_write::<S>(&l)),
                (
                    reads.iter().any(|x| x.as_register() == r),
                    write.as_register() == r
                ),
                "{} {op:?} r{i}",
                S::PROFILE_ID
            );
        }
        pair::check::<S>(point.location, raw, op);
    } else {
        pair::reject::<S>(point.location, raw);
        assert!(S::form(&op).is_err(), "{op:?}");
        assert!(S::encode_one(&op, &point.location).is_err(), "{op:?}");
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for d in 0..8u8 {
        for n in 0..8u8 {
            let [t1, copy, expansion, square, allowed]: [u32; 5] = rows
                .expected("thumb-mul", &[d.into(), n.into()])
                .try_into()
                .unwrap();
            assert_eq!(allowed, u32::from(d != n));
            let d = LowRegister::new(d).unwrap();
            let n = LowRegister::new(n).unwrap();
            let save = Thumb::ShiftImmediate {
                kind: ShiftKind::LogicalLeft,
                destination: n,
                source: d,
                amount: 0,
            };
            let mul = Thumb::Alu {
                operation: ThumbAluOperation::Multiply,
                destination: d,
                source: n,
            };
            for (pc, word, op, valid, reads, write) in [
                (0, copy, save, true, &[d][..], n),
                (2, t1, mul, allowed == 1, &[d, n][..], d),
            ] {
                let at = AnalysisPoint::thumb(pc, User);
                let raw = u16::try_from(word).unwrap().to_le_bytes();
                check::<Arm7TdmiThumb>(at, &raw, op, valid, reads, write);
                check::<Arm946EsThumb>(at, &raw, Thumb5::Armv4T(op), valid, reads, write);
            }
            // MULS d,n,d is the documented expansion. MUL n,d,d is
            // the square used by the compiler in ARM state.
            for (word, set_flags, dest, left) in [(expansion, true, d, n), (square, false, n, d)] {
                let op = Arm::Multiply {
                    condition: Condition::Always,
                    set_flags,
                    accumulate: false,
                    destination: dest.as_register(),
                    multiplicand: left.as_register(),
                    multiplier: d.as_register(),
                    addend: Register::new(0).unwrap(),
                };
                let at = AnalysisPoint::arm(0, User);
                let raw = word.to_le_bytes();
                let reads = [left, d];
                check::<Arm7TdmiArm>(at, &raw, op, allowed == 1, &reads, dest);
                check::<Arm946EsArm>(at, &raw, Arm5::Armv4T(op), allowed == 1, &reads, dest);
            }
        }
    }
}
