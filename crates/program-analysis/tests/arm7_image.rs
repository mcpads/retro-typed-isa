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
        assert!(matches!(
            result,
            Err(ImageError::Write { input: 1, operand: 0, part, address })
                if part == target && address == ptr
        ));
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

#[test]
fn a_write_needs_one_complete_exception_in_every_overlapping_region() {
    let code = [(AT.location, op(0xe581_0000))]; // STR r0,[r1]
    let field = span(0x150, 4);
    let allowed = [field];
    let first = ImageRegion {
        bytes: span(0x140, 0x40),
        exceptions: &allowed,
    };
    let verify = |extras: &[ByteSpan]| {
        let second = ImageRegion {
            bytes: field,
            exceptions: extras,
        };
        Image::<Arm>::new(&code)
            .with_regions(&[first, second])
            .verify(AT, &[r1()], &[(r1(), field.first())], &ALL)
    };
    verify(&allowed).unwrap();
    for split in [
        &[][..],
        &[span(0x150, 2), span(0x152, 2)],
        &[span(0x150, 3), span(0x151, 3)],
    ] {
        assert!(matches!(
            verify(split),
            Err(ImageError::Write {
                part: ImagePart::Region(1),
                input: 0,
                operand: 0,
                ..
            })
        ));
    }
}

#[test]
fn every_supplied_word_is_protected_even_if_the_store_uses_only_entry_registers() {
    let code = [(AT.location, op(0x1581_0004))]; // STRNE r0,[r1,#4]
    let words = [(0xffff_fffc, [0; 4]), (0x120, [1; 4])];
    let image = Image::<Arm>::new(&code).with_literals(&words);
    for (address, _) in words {
        let check = image.verify(AT, &[r1()], &[(r1(), address - 4)], &ALL);
        assert!(matches!(
            check, Err(ImageError::Write { part: ImagePart::Literal(word), address: first, .. })
                if word == address && first == address
        ));
    }
}

#[test]
fn the_output_check_covers_each_fixed_byte_even_outside_the_graph() {
    use program_analysis::memory::OutputError;

    // The first instruction is unreachable from AT. Neither constant is loaded.
    let code = [(0x118, op(0xe1a0_1001)), (0x100, op(0xe1a0_0000))];
    let words = [(0xffff_fffc, [1, 2, 3, 4]), (0x120, [9, 8, 7, 6])];
    let image = Image::<Arm>::new(&code)
        .with_literals(&words)
        .prepare()
        .unwrap();
    let facts = image.verify(AT, &[], &[], &ALL).unwrap();
    assert_eq!(facts.graph().facts().instructions().len(), 1);

    // A header, interleaved byte lanes and a gap in the image.
    let output = [
        0xff, 0x00, 0x01, 0x00, 0x10, 0xa0, 0xa0, 0xe1, 0xe1, 1, 2, 3, 4, 0xaa, 9, 8, 7, 6,
    ];
    let offset = |a| match a {
        0x100..=0x103 => Some(1 + (a - 0x100) as usize * 2),
        0x118..=0x11b => Some(2 + (a - 0x118) as usize * 2),
        0x120..=0x123 => Some(14 + (a - 0x120) as usize),
        0xffff_fffc..=u32::MAX => Some(9 + (a - 0xffff_fffc) as usize),
        _ => None,
    };
    image.check_output(&output, offset).unwrap();
    for (start, part) in [
        (0x100, ImagePart::Instruction(1)),
        (0x118, ImagePart::Instruction(0)),
        (0x120, ImagePart::Literal(0x120)),
        (0xffff_fffc, ImagePart::Literal(0xffff_fffc)),
    ] {
        for address in start..=start + 3 {
            let mut changed = output;
            let index = offset(address).unwrap();
            changed[index] ^= 0x80;
            assert_eq!(
                image.check_output(&changed, offset),
                Err(OutputError::Mismatch {
                    part,
                    address,
                    offset: index,
                    expected: output[index],
                    actual: changed[index],
                })
            );
            assert_eq!(
                image.check_output(&output, |pc| offset(pc).filter(|_| pc != address)),
                Err(OutputError::Unmapped { part, address })
            );
        }
    }
    assert_eq!(
        image.check_output(&output[..17], offset),
        Err(OutputError::Outside {
            part: ImagePart::Literal(0x120),
            address: 0x123,
            offset: 17
        })
    );
    // The two matching high bytes cannot witness distinct installed bytes.
    assert_eq!(
        image.check_output(&output, |a| if a == 0x103 { Some(8) } else { offset(a) }),
        Err(OutputError::Collision {
            first: 0x11b,
            second: 0x103,
            offset: 8
        })
    );
    assert_eq!(
        Image::<Arm>::new(&[])
            .prepare()
            .unwrap()
            .check_output(&output, offset),
        Err(OutputError::Empty)
    );
}
