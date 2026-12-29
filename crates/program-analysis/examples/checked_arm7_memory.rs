//! Example IRQ entry and logical permissions supplied by a caller.
//! The ISA library has no built-in RAM ranges or device assumptions.
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register, decode_arm_bytes};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::{Error, verify_arm_offset},
    memory::{Policy, Reason, Violation, arm7},
};
use typed_isa_core::{AccessKind::Write, AccessOccurrence::Conditional};

fn main() {
    let at = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    let r1 = at.register_location(Register::new(1).unwrap());
    let base = 0x0200_0000;
    let read = |r| (r == r1).then_some(base);
    let field = ByteSpan::new(base + 4, 4).unwrap();

    // The original unconditional field check remains strict.
    let store = decode_arm_bytes(&0xe581_0004_u32.to_le_bytes()).unwrap();
    let expected = verify_arm_offset::<Arm7TdmiArm>(&store, at, 2, read).unwrap();
    assert_eq!(expected.kind, Write);
    assert_eq!(expected.bytes, field);
    let store_ne = decode_arm_bytes(&0x1581_0004_u32.to_le_bytes()).unwrap();
    assert_eq!(
        verify_arm_offset::<Arm7TdmiArm>(&store_ne, at, 2, read),
        Err(Error::Unsupported)
    );

    // Keep STRNE unchanged. The caller can use the same physical register
    // lookup with an individual instruction in a path or IRQ check.
    let ops = arm7::arm_operands(&store_ne, at, read).unwrap();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].source.occurrence, Conditional);
    assert_eq!(ops[0].check_alignment(2), Ok(expected));

    // Check every reachable access. The final byte is protected even if
    // the instruction only writes on one outcome of the predicate.
    let r1 = Location::Register(r1);
    let facts = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(
        &[(at.location, store_ne)],
        at,
        &[r1],
        &[(r1, base)],
    )
    .unwrap();
    let graph_ops = facts.memory_operands(0).unwrap();
    assert_eq!(graph_ops[0].source, &ops[0].source);
    assert_eq!(graph_ops[0].bytes, Ok(field));
    let allow = Policy {
        writable: &[field],
        ..Policy::default()
    };
    facts.verify_memory(&allow).unwrap();
    let deny = Policy {
        protected: &[ByteSpan::new(base + 7, 1).unwrap()],
        ..allow
    };
    let error = facts.verify_memory(&deny).unwrap_err();
    assert!(matches!(
        error,
        Violation::Operand {
            input: 0,
            kind: Write,
            reason: Reason::Protected {
                address: 0x0200_0007,
                ..
            },
            ..
        }
    ));
    println!(
        "STRNE {:#010x}..={:#010x} ({:?})",
        field.first(),
        field.last(),
        ops[0].source.occurrence
    );
    println!("{error}");

    // The caller supplies only established register values. With no r0
    // fact the comparison cannot rule out a write to the protected byte.
    let cmp = decode_arm_bytes(&0xe350_0000_u32.to_le_bytes()).unwrap();
    let r0 = Location::Register(at.register_location(Register::new(0).unwrap()));
    let code = [(at.location, cmp), (at.location + 4, store_ne)];
    for value in [Some(0), Some(1), None] {
        let mut inputs = vec![(r1, base)];
        if let Some(n) = value {
            inputs.push((r0, n));
        }
        let f = RegisterAnalysis::<Arm7TdmiArm>::analyze_with_inputs(&code, at, &[r0, r1], &inputs)
            .unwrap();
        let guards = f.arm_predicates();
        assert_eq!(guards.executes(1), value.map(|n| n != 0));
        assert!(f.verify_memory(&deny).is_err());
        let result = guards.verify_memory(&deny);
        assert_eq!(result.is_ok(), value == Some(0));
        println!(
            "CMP r0,#0 with r0={value:?}, STRNE guard {:?}",
            guards.executes(1)
        );
    }
}
