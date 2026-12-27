//! ARM DDI 0100I A4 AND, STRB and A5.2 scaled register offset.
use super::Rows;
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn product(a: u32, b: u32, same: bool) -> Vec<u32> {
    let at = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    let reg = |i| Location::Register(at.register_location(Register::new(i).unwrap()));
    let words = [
        0xe201_1000 | a,
        0xe202_2000 | b,
        0x17c1_0080 | if same { 1 } else { 2 },
    ];
    let code: [_; 3] = std::array::from_fn(|i| {
        (
            at.location + i as u32 * 4,
            arm7tdmi::decode_arm_bytes(&words[i].to_le_bytes()).unwrap(),
        )
    });
    let analysis = RegisterAnalysis::<Arm7TdmiArm>::analyze(&code, at, &[reg(1), reg(2)]).unwrap();
    let cases = analysis.memory_cases(2).unwrap();
    let mut starts = Vec::new();
    let mut unknown = false;
    for case in cases.alternatives() {
        let [op] = case.as_slice() else {
            panic!("expected one STRB access")
        };
        assert_eq!(op.source.kind, AccessKind::Write);
        assert_eq!(op.source.occurrence, AccessOccurrence::Conditional);
        match op.bytes {
            Ok(bytes) => {
                assert_eq!(bytes.first(), bytes.last());
                starts.push(bytes.first());
            }
            Err(Error::Unresolved) => unknown = true,
            Err(e) => panic!("unexpected error {e}"),
        }
    }
    let writable = [ByteSpan::new(0, 766).unwrap()];
    let check = |protected: &[ByteSpan]| {
        analysis.verify_memory(&Policy {
            writable: &writable,
            protected,
            ..Policy::default()
        })
    };
    let rejected = |reason| {
        Err(Violation::Operand {
            input: 2,
            operand: 0,
            kind: AccessKind::Write,
            reason,
        })
    };
    if unknown {
        assert_eq!(cases.alternatives().len(), 1);
        assert!(cases.strided().is_none());
        assert_eq!(check(&[]), rejected(Reason::Address(Error::Unresolved)));
        return vec![0];
    }
    assert!(!starts.is_empty());
    assert_eq!(check(&[]), Ok(()));
    starts.sort_unstable();
    let mut result = vec![starts.len() as u32, u32::from(cases.strided().is_some())];
    result.extend_from_slice(&starts);
    if let Some(series) = cases.strided() {
        starts.dedup();
        assert_eq!(series.indices(), 0..=starts.len() as u32 - 1);
        for (i, start) in starts.into_iter().enumerate() {
            assert_eq!(series.element(i as u32), ByteSpan::new(start, 1));
        }
    }
    // Ask the policy separately so even an incorrect compression that
    // happens to have the right number of elements can be detected.
    for address in [
        0,
        1,
        2,
        3,
        4,
        8,
        0x80,
        a + 2 * if same { a } else { b },
        766,
    ] {
        let outcome = check(&[ByteSpan::new(address, 1).unwrap()]);
        if outcome.is_err() {
            assert_eq!(outcome, rejected(Reason::Protected { region: 0, address }));
        }
        result.push(u32::from(outcome.is_err()));
    }
    result
}

pub(super) fn compare(rows: &mut Rows) {
    let masks = [
        0, 1, 2, 3, 5, 7, 8, 15, 31, 63, 0x55, 0x80, 0xaa, 0xfe, 0xff,
    ];
    for a in masks {
        for b in masks {
            for same in [false, true] {
                rows.check("product", &[a, b, u32::from(same)], product(a, b, same));
            }
        }
    }
}
