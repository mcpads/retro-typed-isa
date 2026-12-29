//! Observe the two possible read permissions and the addresses themselves.
//! An unreachable SH continuation contributes an empty T mask.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{Operand, Policy},
};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn words<L>(cases: Vec<Vec<Operand<'_, L>>>, kind: AccessKind) -> Vec<u32> {
    let mut starts = Vec::new();
    for case in cases {
        let [op] = case.as_slice() else {
            panic!("expected one transfer per executing path");
        };
        assert_eq!(op.source.kind, kind);
        let occurrence = match kind {
            AccessKind::Read => AccessOccurrence::Always,
            AccessKind::Write => AccessOccurrence::Conditional,
        };
        assert_eq!(op.source.occurrence, occurrence);
        let span = op.bytes.unwrap();
        assert_eq!(span.last() - span.first(), 3);
        starts.push(span.first());
    }
    starts.sort_unstable();
    starts.dedup();
    starts
}

fn arm(rows: &mut Rows, base: u32, input: Option<u32>, imm: u32, store: bool) {
    use arm7tdmi::{AnalysisPoint, Location, ProcessorMode, Register};
    let key = [
        base,
        u32::from(input.is_some()),
        input.unwrap_or_default(),
        imm,
        u32::from(store),
    ];
    let expected = rows.expected("guardedBase", &key);
    let at = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    let reg = |n| Location::Register(at.register_location(Register::new(n).unwrap()));
    let mut bindings = vec![(reg(1), base)];
    if let Some(x) = input {
        bindings.push((reg(0), x));
    }
    let advances = if store { 0x1481_2004 } else { 0x1281_1004 };
    macro_rules! observe {
        ($cpu:ty, $decode:path) => {{
            let code = [0xe350_0000 | imm, advances, 0xe591_3000]
                .into_iter()
                .enumerate()
                .map(|(i, word)| {
                    (
                        at.location + 4 * i as u32,
                        $decode(&word.to_le_bytes()).unwrap(),
                    )
                })
                .collect::<Vec<_>>();
            let facts = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                &code,
                at,
                &[reg(0), reg(1)],
                &bindings,
            )
            .unwrap();
            let g = facts.guarded();
            let reads = words(g.memory_cases(2).unwrap(), AccessKind::Read);
            let update = g.memory_cases(1).unwrap();
            let writes = if store {
                words(update, AccessKind::Write)
            } else {
                assert!(update.iter().all(Vec::is_empty));
                Vec::new()
            };
            assert_eq!(g.values_before(2, &reg(1)).unwrap(), reads);
            let mut actual = Vec::new();
            for allowed in [base, base + 4] {
                let policy = Policy {
                    readable: &[ByteSpan::new(allowed, 4).unwrap()],
                    writable: &[ByteSpan::new(base, 4).unwrap()],
                    protected: &[],
                };
                actual.push(u32::from(g.verify_memory(&policy).is_ok()));
            }
            actual.push(reads.len() as u32);
            actual.extend(reads);
            actual.extend(writes);
            assert_eq!(actual, expected, "{} {key:x?}", stringify!($cpu));
        }};
    }
    observe!(arm7tdmi::Arm7TdmiArm, arm7tdmi::decode_arm_bytes);
    observe!(arm946e_s::Arm946EsArm, arm946e_s::decode_arm_bytes);
}

fn sh(rows: &mut Rows, before: u32, take_on: u32, after: u32) {
    let key = [before, take_on, after];
    let expected = rows.expected("guardedSlot", &key);
    // CLRT, SETT or NOP. BT/S and BF/S at 2 target 10. The BTs
    // at 6 and 10 both exit the inventory on either outcome.
    let producer = [0x0008, 0x0018, 0x0009][before as usize];
    let branch = [0x8f02, 0x8d02][take_on as usize];
    let slot = [0x0008, 0x0018][after as usize];
    macro_rules! observe {
        ($cpu:ty, $at:expr, $decode:expr) => {{
            let t = Location::SrField(SrField::T);
            let code = [
                (0, producer),
                (2, branch),
                (4, slot),
                (6, 0x8908),
                (10, 0x8908),
            ]
            .map(|(pc, w)| (pc, $decode(w)));
            let facts = RegisterAnalysis::<$cpu>::analyze(&code, $at, &[t]).unwrap();
            let g = facts.guarded();
            let mask = |input| {
                let i = (0..code.len())
                    .find(|&j| facts.graph().input_index(j) == Some(input))
                    .unwrap();
                let bits = g.flags_before(i).unwrap();
                assert_eq!(g.reachable(i), bits != 0);
                assert_eq!(g.branch_taken(i), (bits != 0).then_some(bits == 2));
                u32::from(bits)
            };
            assert_eq!(
                [mask(3), mask(4)],
                expected[..],
                "{} {key:?}",
                stringify!($cpu)
            );
        }};
    }
    {
        use sh2::{Location, Sh2, SrField};
        let decode = |w: u16| sh2::decode_bytes(&w.to_be_bytes()).unwrap();
        observe!(Sh2, 0, decode);
    }
    {
        use sh4::{
            AnalysisPoint, FloatBank, GeneralRegisterBank, Location, Sh4Pr0Sz0, Sh4Profile, SrField,
        };
        let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
            0,
            GeneralRegisterBank::Primary,
            FloatBank::Primary,
        );
        let decode = |w: u16| sh4::decode_bytes(&w.to_le_bytes(), Sh4Pr0Sz0::FPSCR).unwrap();
        observe!(Sh4Pr0Sz0, at, decode);
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for base in [0, 0x0200_0000, 0xffff_fff8] {
        for input in [Some(0), Some(1), Some(u32::MAX), None] {
            for imm in 0..=1 {
                for store in [false, true] {
                    arm(rows, base, input, imm, store);
                }
            }
        }
    }
    for before in 0..=2 {
        for take_on in 0..=1 {
            for after in 0..=1 {
                sh(rows, before, take_on, after);
            }
        }
    }
}
