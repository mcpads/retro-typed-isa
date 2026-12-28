//! DDI 0100I A3.2 and A4. Decode each producer and store independently
//! for both ARM profiles. The protected byte is the last byte of the word.
use super::Rows;
use arm7tdmi::{AnalysisPoint, Condition, Location, ProcessorMode, Register};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::AccessKind;

const AT: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);

fn reg(r: u8) -> Location {
    Location::Register(AT.register_location(Register::new(r).unwrap()))
}

fn stores(
    rows: &mut Rows,
    tag: &'static str,
    args: &[u32],
    producer: u32,
    values: &[(Location, u32)],
) {
    use Condition::*;
    let policy = Policy {
        readable: &[],
        writable: &[ByteSpan::new(0x0200_0004, 4).unwrap()],
        protected: &[ByteSpan::new(0x0200_0007, 1).unwrap()],
    };
    let blocked = Err(Violation::Operand {
        input: 1,
        operand: 0,
        kind: AccessKind::Write,
        reason: Reason::Protected {
            region: 0,
            address: 0x0200_0007,
        },
    });
    let mut inputs = vec![(reg(1), 0x0200_0000)];
    inputs.extend_from_slice(values);
    for (cc, condition) in [
        Equal,
        NotEqual,
        CarrySet,
        CarryClear,
        Negative,
        PositiveOrZero,
        Overflow,
        NoOverflow,
        UnsignedHigher,
        UnsignedLowerOrSame,
        SignedGreaterOrEqual,
        SignedLessThan,
        SignedGreaterThan,
        SignedLessOrEqual,
        Always,
    ]
    .into_iter()
    .enumerate()
    {
        let store = ((cc as u32) << 28) | 0x0581_0004;
        let mut key = args.to_vec();
        key.push(cc as u32);
        let expected = rows.expected(tag, &key);
        macro_rules! check {
            ($cpu:ty, $decode:path) => {{
                let code = [
                    (AT.location, $decode(&producer.to_le_bytes()).unwrap()),
                    (AT.location + 4, $decode(&store.to_le_bytes()).unwrap()),
                ];
                let facts = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                    &code,
                    AT,
                    &[reg(0), reg(1), reg(2)],
                    &inputs,
                )
                .unwrap();
                assert_eq!(facts.verify_memory(&policy), blocked);
                let guarded = facts.arm_predicates();
                let taken = guarded.executes(1);
                assert_eq!(guarded.condition_before(1, condition), taken);
                let check = guarded.verify_memory(&policy);
                if check.is_err() {
                    assert_eq!(check, blocked);
                }
                assert_eq!(
                    [taken.map_or(2, u32::from), u32::from(check.is_err())].as_slice(),
                    expected,
                    "{} {tag} {key:?}",
                    stringify!($cpu),
                );
            }};
        }
        check!(arm7tdmi::Arm7TdmiArm, arm7tdmi::decode_arm_bytes);
        check!(arm946e_s::Arm946EsArm, arm946e_s::decode_arm_bytes);
    }
}

pub(super) fn compare(rows: &mut Rows) {
    let edges = [
        0,
        1,
        2,
        0x7fff_ffff,
        0x8000_0000,
        0x8000_0001,
        0xffff_fffe,
        0xffff_ffff,
    ];
    // Data processing with S=1, Rn=r0, Rm=r2, Rd=r3 if applicable.
    for (op, word) in [
        (0, 0xe010_3002),
        (1, 0xe030_3002),
        (2, 0xe050_3002),
        (3, 0xe070_3002),
        (4, 0xe090_3002),
        (8, 0xe110_0002),
        (9, 0xe130_0002),
        (10, 0xe150_0002),
        (11, 0xe170_0002),
        (12, 0xe190_3002),
        (13, 0xe1b0_3002),
        (14, 0xe1d0_3002),
        (15, 0xe1f0_3002),
    ] {
        for a in edges {
            for b in edges {
                stores(
                    rows,
                    "armGuard",
                    &[op, a, b],
                    word,
                    &[(reg(0), a), (reg(2), b)],
                );
            }
        }
    }
    for a in [0, 1, 0x8000_0000, 0xffff_ffff] {
        for predicate in 0..15 {
            // CMPcc r0,#0
            stores(
                rows,
                "armConditional",
                &[a, predicate],
                (predicate << 28) | 0x0350_0000,
                &[(reg(0), a)],
            );
        }
    }
    stores(rows, "armUnknown", &[], 0xe150_0002, &[]);
}
