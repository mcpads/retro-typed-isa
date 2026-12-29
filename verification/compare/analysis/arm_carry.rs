//! ARM DDI 0100I A4.1.2, A4.1.61, A4.1.65, A5.1. Feed literal
//! instructions to each profile. The Lean stream supplies the decisions.
use super::Rows;
use arm7tdmi::{AnalysisPoint, Condition, Location, ProcessorMode, Register};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::AccessKind;

const AT: AnalysisPoint = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
const RAM: u32 = 0x0200_0000;

fn reg(r: u8) -> Location {
    Location::Register(AT.register_location(Register::new(r).unwrap()))
}

// The first word either leaves the independent entry alone or sets
// flags by CMP r4,#1. The last three words are STRCS, STRNE, STRGE.
fn run(producer: u32, a: u32, b: u32, count: u32, seed: u32, expected: &[u32]) {
    use Condition::*;
    let r4 = [0, 0, 1, 0x8000_0000][seed as usize];
    let words = [
        if seed == 0 { 0xe1a0_6006 } else { 0xe354_0001 },
        producer,
        0x2581_0000,
        0x1581_0004,
        0xa581_0008,
    ];
    let inputs = [
        (reg(0), a),
        (reg(1), RAM),
        (reg(2), b),
        (reg(4), r4),
        (reg(5), count),
    ];
    let conditions = [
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
    ];
    assert_eq!(expected.len(), 18);
    macro_rules! probe {
        ($cpu:ty, $decode:path) => {{
            let code: [_; 5] = std::array::from_fn(|i| {
                (
                    AT.location + 4 * i as u32,
                    $decode(&words[i].to_le_bytes()).unwrap(),
                )
            });
            let facts = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                &code,
                AT,
                &inputs.map(|v| v.0),
                &inputs,
            )
            .unwrap();
            let guards = facts.arm_predicates();
            let observed = conditions.map(|cc| guards.condition_before(2, cc).map_or(2, u32::from));
            assert_eq!(
                observed,
                &expected[..15],
                "{} {words:08x?}, a={a:x} b={b:x} count={count:x} r4={r4:x}",
                stringify!($cpu)
            );
            for (i, cc) in [2, 1, 10].into_iter().enumerate() {
                assert_eq!(guards.executes(2 + i).map_or(2, u32::from), expected[cc]);
                let address = RAM + 4 * i as u32 + 3;
                let policy = Policy {
                    readable: &[],
                    writable: &[ByteSpan::new(RAM, 12).unwrap()],
                    protected: &[ByteSpan::new(address, 1).unwrap()],
                };
                let denied = Err(Violation::Operand {
                    input: 2 + i,
                    operand: 0,
                    kind: AccessKind::Write,
                    reason: Reason::Protected { region: 0, address },
                });
                assert_eq!(facts.verify_memory(&policy), denied);
                assert_eq!(
                    guards.verify_memory(&policy),
                    if expected[15 + i] == 0 {
                        Ok(())
                    } else {
                        denied
                    }
                );
            }
        }};
    }
    probe!(arm7tdmi::Arm7TdmiArm, arm7tdmi::decode_arm_bytes);
    probe!(arm946e_s::Arm946EsArm, arm946e_s::decode_arm_bytes);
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
    // ADCS, SBCS, RSCS or CMP with Rm=r2, optionally rotated through C.
    for (op, word) in [
        (5, 0x00b0_3002),
        (6, 0x00d0_3002),
        (7, 0x00f0_3002),
        (10, 0x0150_0002),
    ] {
        for rotate in 0..2 {
            for cond in [2, 3, 14] {
                let producer = (cond << 28) | word | (rotate * 0x60);
                for a in edges {
                    for b in edges {
                        for seed in 0..4 {
                            let expected =
                                rows.expected("armCarry", &[op, rotate, cond, a, b, seed]);
                            run(producer, a, b, 0, seed, &expected);
                        }
                    }
                }
            }
        }
    }
    // MOVS r3,r2,shift. Vary all immediate counts and all low bytes
    // of Rs=r5, with nonzero upper bits that must be ignored.
    let bits = [
        0,
        1,
        0x7fff_ffff,
        0x8000_0000,
        0x8000_0001,
        0x536a_f02c,
        0xaaaa_aaaa,
        0xffff_ffff,
    ];
    for kind in 0..4 {
        for (reg, limit) in [(0, 32), (1, 256)] {
            for count in 0..limit {
                let field = if reg == 0 { count << 7 } else { 0x510 };
                let producer = 0xe1b0_3002 | (kind << 5) | field;
                for value in bits {
                    for seed in 0..4 {
                        let expected = rows.expected("armShift", &[kind, reg, count, value, seed]);
                        run(producer, 0, value, 0xa5ff_dc00 | count, seed, &expected);
                    }
                }
            }
        }
    }
}
