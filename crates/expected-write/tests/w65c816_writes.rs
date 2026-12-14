use expected_write::{
    ImageRegion, RegionKind, ResizePlan, TypedSource, TypedSources, WriteIntent, WritePlan,
    WriteSite,
};
use w65c816::{
    AddressingMode as A, AssembledProgram, Assembler, CodeLocation, CpuMode, Instruction,
    Mnemonic as M, Operand as O, W65C816M16X16, bind_program_writes,
};

const ENTRY: CodeLocation = CodeLocation::new(0x89, 0x8000);

fn offsets(pc: &CodeLocation, byte: usize) -> Option<usize> {
    let address = pc.program_counter().checked_add(byte.try_into().ok()?)?;
    (pc.bank() == 0x89).then_some(1 + usize::from(address.checked_sub(0x8000)?))
}

fn site(original: &[u8]) -> WriteSite<'_> {
    WriteSite {
        id: "install",
        owner: "test",
        purpose: "change immediate widths",
        offset: 1,
        expected_original: original,
    }
}

fn routine() -> AssembledProgram {
    Assembler::new()
        .emit(Instruction::new(M::Sep, A::ImmediateByte, O::Byte(0x20)))
        .emit(Instruction::new(M::Lda, A::Immediate, O::Byte(0x11)))
        .emit(Instruction::new(M::Sep, A::ImmediateByte, O::Byte(0x10)))
        .emit(Instruction::new(M::Ldx, A::Immediate, O::Byte(0x22)))
        .emit(Instruction::new(M::Rep, A::ImmediateByte, O::Byte(0x20)))
        .emit(Instruction::new(M::Lda, A::Immediate, O::Word(0x4433)))
        .assemble(ENTRY, CpuMode::NATIVE_M16_X16)
        .unwrap()
}

#[test]
fn all_width_pairs_preserve_read_boundaries_across_image_growth() {
    let mut sources = TypedSources::new();
    let original = [0x55, 1, 2, 3, 4, 5];
    let writes = bind_program_writes(
        &mut sources,
        "code",
        site(&original[1..]),
        "loads",
        &routine(),
        offsets,
    )
    .unwrap();
    let entries: Vec<_> = writes
        .iter()
        .map(|write| {
            let WriteIntent::MachineCode(p) = &write.intent else {
                panic!("missing code provenance")
            };
            (
                write.offset,
                p.isa_profile_id.as_str(),
                write.expected_original.as_slice(),
            )
        })
        .collect();
    assert_eq!(
        entries,
        [
            (1, "w65c816-m16-x16", &[1, 2][..]),
            (3, "w65c816-m8-x16", &[3, 4, 5]),
            (7, "w65c816-m8-x8", &[]),
            (11, "w65c816-m16-x8", &[]),
        ]
    );
    let expected = [
        0x55, 0xe2, 0x20, 0xa9, 0x11, 0xe2, 0x10, 0xa2, 0x22, 0xc2, 0x20, 0xa9, 0x33, 0x44,
    ];
    let mut plan = WritePlan::new()
        .resize(ResizePlan {
            owner: "test".into(),
            purpose: "append code".into(),
            expected_input_len: original.len(),
            output_len: expected.len(),
        })
        .region(ImageRegion {
            id: "code".into(),
            reason: "routine".into(),
            range: 1..expected.len(),
            kind: RegionKind::MachineCode,
        });
    plan.writes = writes;
    assert_eq!(plan.apply(&original, Some(&sources)).unwrap(), expected);
    plan.audit(&original, &expected, Some(&sources)).unwrap();
    let mut stale = original;
    stale[5] ^= 1;
    assert!(plan.apply(&stale, Some(&sources)).is_err());
    let mut altered = expected;
    altered[13] ^= 1;
    assert!(plan.audit(&original, &altered, Some(&sources)).is_err());
    let WriteIntent::MachineCode(p) = &mut plan.writes[1].intent else {
        unreachable!()
    };
    p.isa_profile_id = "w65c816-m8-x8".into();
    assert!(plan.apply(&original, Some(&sources)).is_err());
}

#[test]
fn no_partial_registration_after_late_mapping_failure_or_id_collision() {
    let mut sources = TypedSources::new();
    let p = routine();
    let last_byte_missing = |pc: &CodeLocation, byte| offsets(pc, byte).filter(|&n| n != 13);
    assert!(
        bind_program_writes(
            &mut sources,
            "code",
            site(&[]),
            "loads",
            &p,
            last_byte_missing
        )
        .is_err()
    );
    let first =
        TypedSource::<W65C816M16X16>::from_run(p.bytes(), &p.instruction_spans()[..1]).unwrap();
    sources
        .bind("other", site(&[]), "loads+a", first.clone(), offsets)
        .unwrap();
    assert!(bind_program_writes(&mut sources, "code", site(&[]), "loads", &p, offsets).is_err());
    sources
        .bind("other", site(&[]), "loads+0", first, offsets)
        .unwrap();
}

#[test]
fn a_decodable_literal_is_never_part_of_a_code_run() {
    let nop = Instruction::new(M::Nop, A::Implied, O::None);
    for position in 0..=2 {
        let mut asm = Assembler::new();
        for i in 0..=2 {
            if i == position {
                asm.data([0xea]);
            }
            if i < 2 {
                asm.emit(nop.clone());
            }
        }
        let program = asm.assemble(ENTRY, CpuMode::NATIVE_M8_X8).unwrap();
        assert_eq!(program.bytes(), [0xea; 3]);
        assert!(
            bind_program_writes(
                &mut TypedSources::new(),
                "code",
                site(&[]),
                "test",
                &program,
                offsets
            )
            .is_err()
        );
    }
}

#[test]
fn reject_an_empty_program_overlong_original_or_address_overflow() {
    let p = routine();
    let empty = Assembler::new()
        .assemble(ENTRY, CpuMode::NATIVE_M8_X8)
        .unwrap();
    let mut sources = TypedSources::new();
    for (program, write) in [
        (&empty, site(&[])),
        (&p, site(&[0; 14])),
        (
            &p,
            WriteSite {
                offset: usize::MAX - 1,
                ..site(&[])
            },
        ),
        (
            &p,
            WriteSite {
                id: " ",
                ..site(&[])
            },
        ),
    ] {
        assert!(
            bind_program_writes(&mut sources, "code", write, "load", program, offsets).is_err()
        );
    }
    assert!(bind_program_writes(&mut sources, "code", site(&[]), " ", &p, offsets).is_err());
    bind_program_writes(&mut sources, "code", site(&[]), "load", &p, offsets).unwrap();
}
