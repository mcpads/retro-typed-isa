//! Immutable bytes used in an analysis remain protected under a broad
//! write policy. Include a conditional byte store and an unreachable word.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm as Arm, Location, ProcessorMode, Register, decode_arm_bytes,
};
use program_analysis::{
    AnalysisError, ByteSpan,
    alignment::Error,
    memory::{Image, ImageError, ImagePart, ImageRegion, Policy, Reason, Violation},
};
use typed_isa_core::AccessKind::Write;
const AT: AnalysisPoint = AnalysisPoint::arm(0x100, ProcessorMode::Irq);
fn span(first: u32, n: u32) -> ByteSpan {
    ByteSpan::new(first, n).unwrap()
}
fn r1() -> Location {
    Location::Register(AT.register_location(Register::new(1).unwrap()))
}
fn op(bits: u32) -> arm7tdmi::ArmInstruction {
    decode_arm_bytes(&bits.to_le_bytes()).unwrap()
}
const ALL: Policy<'static> = Policy {
    readable: &[ByteSpan::ALL],
    writable: &[ByteSpan::ALL],
    protected: &[],
};

#[test]
fn conditional_write_cannot_alias_its_source_word_or_any_supplied_instruction() {
    let code = [
        (0x118, op(0xe1a0_0000)),
        (0x104, op(0x15c1_0000)),
        (0x100, op(0xe59f_1018)),
    ];
    for (ptr, target) in [
        (0x123u32, ImagePart::Literal(0x120)),
        (0x11b, ImagePart::Instruction(0)),
        (0x104, ImagePart::Instruction(1)),
        (0x101, ImagePart::Instruction(2)),
    ] {
        let words = [(0x120, ptr.to_le_bytes())];
        let result = Image::<Arm>::new(&code)
            .with_literals(&words)
            .verify(AT, &[r1()], &[], &ALL);
        assert!(
            matches!(result,Err(ImageError::Write{input:1,operand:0,part,address}) if part==target && address==ptr)
        );
    }
    let image = Image::<Arm>::new(&code);
    assert!(matches!(
        image.verify(AT, &[r1()], &[], &ALL),
        Err(ImageError::Memory(Violation::Operand {
            input: 1,
            kind: Write,
            reason: Reason::Address(Error::Unresolved),
            ..
        }))
    ));
    assert!(matches!(
        image
            .with_literals(&[(0x118, [0; 4])])
            .verify(AT, &[r1()], &[], &ALL),
        Err(ImageError::Analysis(AnalysisError::Literal(0x118)))
    ));
    let words = [(0x120, 0x124u32.to_le_bytes())];
    let a = Image::<Arm>::new(&code)
        .with_literals(&words)
        .verify(AT, &[r1()], &[], &ALL)
        .unwrap();
    assert_eq!(a.memory_operands(1).unwrap()[0].bytes, Ok(span(0x124, 1)));
}

#[test]
fn exceptions_must_cover_the_entire_store_and_never_override_other_protection() {
    let code = [(AT.location, op(0xe581_0000))];
    let verify = |hole, policy: &Policy| {
        Image::<Arm>::new(&code)
            .with_literals(&[(0x120, [0; 4])])
            .with_regions(&[ImageRegion {
                bytes: span(0x100, 0x80),
                exceptions: &[hole],
            }])
            .verify(AT, &[r1()], &[(r1(), 0x150)], policy)
    };
    let field = span(0x150, 4);
    verify(field, &ALL).unwrap();
    assert!(matches!(
        verify(span(0x150, 3), &ALL),
        Err(ImageError::Write {
            part: ImagePart::Region(0),
            ..
        })
    ));
    for invalid in [
        span(0xff, 2),
        span(0x17f, 2),
        span(0x103, 1),
        span(0x120, 4),
    ] {
        assert!(matches!(
            verify(invalid, &ALL),
            Err(ImageError::Exception {
                region: 0,
                exception: 0
            })
        ));
    }
    let denied = Policy {
        protected: &[span(0x153, 1)],
        ..ALL
    };
    assert!(matches!(
        verify(field, &denied),
        Err(ImageError::Memory(Violation::Operand {
            reason: Reason::Protected { address: 0x153, .. },
            ..
        }))
    ));
    assert!(matches!(
        verify(field, &Policy::default()),
        Err(ImageError::Memory(Violation::Operand {
            reason: Reason::Outside { .. },
            ..
        }))
    ));
}
