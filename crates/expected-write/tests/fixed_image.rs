use expected_write::{FixedImagePlan, ResolvedMachineCode, TypedSource, WritePlanError, WriteSite};
use sh2::{Instruction as Sh, Sh2};
use z80::{Assembler, Instruction as Z, Z80};

fn site<'a>(id: &'a str, offset: usize, original: &'a [u8]) -> WriteSite<'a> {
    WriteSite {
        id,
        owner: "layout",
        purpose: "install a routine",
        offset,
        expected_original: original,
    }
}

fn z80_offset(pc: &u16, byte: usize) -> Option<usize> {
    let addr = pc.checked_add(u16::try_from(byte).ok()?)?;
    Some(2 + usize::from(addr.checked_sub(0x8000)?))
}

fn assembled() -> z80::AssembledProgram {
    let mut assembler = Assembler::new();
    assembler.emit(Z::Nop).emit(Z::Jp(0x8000));
    assembler.assemble(0x8000).unwrap()
}

#[test]
fn one_image_checks_two_profiles_and_all_non_code_bytes() {
    let input = [0x40, 0, 0, 0, 0, 0, 0x50, 0, 0, 0, 0, 0, 0];
    let program = assembled();
    let mut plan = FixedImagePlan::new();
    plan.metadata(site("header", 0, &[0x40]), &[0x41]).unwrap();
    plan.code(
        site("loop", 2, &[0; 4]),
        "main",
        TypedSource::<Z80>::from_spans(program.bytes(), program.instruction_spans()),
        z80_offset,
    )
    .unwrap();
    plan.protect_bytes("retained", "caller", 6, &[0x50])
        .unwrap();
    plan.data(site("width", 7, &[0]), &[6]).unwrap();
    plan.code(
        site("entry", 8, &[0; 2]),
        "secondary",
        TypedSource::<Sh2>::encode([Sh::Nop], |_| Some(0x2000)).unwrap(),
        |pc, byte| (pc.checked_sub(0x2000)? as usize).checked_add(8 + byte),
    )
    .unwrap();
    plan.protect("footer", "reserved", 10..12);
    let expected = [0x41, 0, 0, 0xc3, 0, 0x80, 0x50, 6, 0, 9, 0, 0, 0];
    assert_eq!(plan.apply(&input).unwrap(), expected);
    plan.audit(&input, &expected).unwrap();
    for offset in 0..input.len() {
        let mut changed = expected;
        changed[offset] ^= 1;
        assert!(plan.audit(&input, &changed).is_err(), "offset {offset}");
    }
    for offset in [0, 2, 5, 6, 7, 9] {
        let mut stale = input;
        stale[offset] ^= 1;
        assert!(plan.apply(&stale).is_err());
        let mut output = expected;
        if offset == 6 {
            output[offset] = stale[offset];
        }
        assert!(plan.audit(&stale, &output).is_err());
    }
    assert!(plan.audit(&input, &expected[..12]).is_err());
}

#[test]
fn rejects_misplaced_instructions_and_an_unmapped_last_byte_before_registration() {
    let program = assembled();
    let mut plan = FixedImagePlan::new();
    let register = |plan: &mut FixedImagePlan, wrong: usize| {
        plan.code(
            site("loop", 2, &[0; 4]),
            "main",
            TypedSource::<Z80>::from_spans(program.bytes(), program.instruction_spans()),
            |pc, byte| {
                let offset = z80_offset(pc, byte)?;
                (offset != wrong).then_some(offset)
            },
        )
    };
    for offset in 2..6 {
        assert!(register(&mut plan, offset).is_err());
    }
    let mut spans = program.instruction_spans().to_vec();
    spans[1].location += 1;
    assert!(
        plan.code(
            site("loop", 2, &[0; 4]),
            "main",
            TypedSource::<Z80>::from_spans(program.bytes(), &spans),
            z80_offset,
        )
        .is_err()
    );
    register(&mut plan, usize::MAX).unwrap();
    assert_eq!(plan.apply(&[0; 6]).unwrap()[2..], *program.bytes());
}

#[test]
fn typed_sources_reject_forged_coverage_instruction_identity_and_decode_records() {
    let program = assembled();
    let bytes = program.bytes();
    let spans = program.instruction_spans();
    let source = TypedSource::<Z80>::from_spans(bytes, spans);
    let records = source.decode(bytes).unwrap();
    assert_eq!(
        records
            .iter()
            .map(|r| (r.offset, r.len))
            .collect::<Vec<_>>(),
        [(0, 1), (1, 3)]
    );
    assert_eq!(source.reassemble(bytes, &records).unwrap(), bytes);
    assert!(source.decode(&[0, 0xc3, 1, 0x80]).is_err());
    assert!(
        TypedSource::<Z80>::from_spans(&[], &[])
            .decode(&[])
            .is_err()
    );
    assert!(
        TypedSource::<Z80>::from_spans(bytes, &spans[..1])
            .decode(bytes)
            .is_err()
    );
    assert!(
        TypedSource::<Z80>::from_spans(&bytes[..3], spans)
            .decode(&bytes[..3])
            .is_err()
    );
    for offset in [0, 2, usize::MAX] {
        let mut changed = spans.to_vec();
        changed[1].offset = offset;
        assert!(
            TypedSource::<Z80>::from_spans(bytes, &changed)
                .decode(bytes)
                .is_err()
        );
    }
    let mut changed = spans.to_vec();
    changed[1].instruction = Z::Jp(0x8001);
    assert!(
        TypedSource::<Z80>::from_spans(bytes, &changed)
            .decode(bytes)
            .is_err()
    );
    let mut changed = spans.to_vec();
    changed[1].bytes = spans[0].bytes.clone();
    assert!(
        TypedSource::<Z80>::from_spans(bytes, &changed)
            .decode(bytes)
            .is_err()
    );
    let mut forged = records.clone();
    forged[1].canonical = records[0].canonical.clone();
    assert!(source.reassemble(bytes, &forged).is_err());
    assert!(source.reassemble(bytes, &records[1..]).is_err());
}

#[test]
fn failure_does_not_reserve_a_name_or_leave_a_partial_write() {
    let mut plan = FixedImagePlan::new();
    let nop = |pc| TypedSource::<Z80>::encode([Z::Nop], |_| Some(pc)).unwrap();
    assert!(TypedSource::<Z80>::encode([], |_| Some(0)).is_err());
    assert!(TypedSource::<Z80>::encode([Z::Nop, Z::Nop], |n| (n == 0).then_some(0)).is_err());
    assert!(
        plan.protect_bytes("prior", "frame", usize::MAX, &[0])
            .is_err()
    );
    assert!(plan.data(site("header", 0, &[0]), &[]).is_err());
    assert!(
        plan.metadata(site("header", usize::MAX, &[0]), &[1])
            .is_err()
    );
    assert!(
        plan.code(site("a", 2, &[0; 2]), "first", nop(0x8000), z80_offset)
            .is_err()
    );
    plan.code(site("a", 2, &[0]), "first", nop(0x8000), z80_offset)
        .unwrap();
    assert!(
        plan.code(site("b", 3, &[0]), "first", nop(0x8001), z80_offset)
            .is_err()
    );
    plan.code(site("b", 3, &[0]), "second", nop(0x8001), z80_offset)
        .unwrap();
    plan.protect_bytes("prior", "frame", 0, &[1]).unwrap();
    assert_eq!(plan.apply(&[1, 0, 0, 0]).unwrap(), [1, 0, 0, 0]);
    assert!(matches!(
        plan.apply(&[0; 4]),
        Err(WritePlanError::ProtectedOriginalMismatch { .. })
    ));
    plan.data(site("overlap", 0, &[1]), &[1]).unwrap();
    assert!(matches!(
        plan.apply(&[1, 0, 0, 0]),
        Err(WritePlanError::OverlappingRegions { .. })
    ));
}

#[test]
fn identical_literal_and_opcode_need_different_ownership() {
    use w65c816::{
        AddressingMode, Assembler, CodeLocation, CpuMode, Instruction, Mnemonic, Operand,
        W65C816M16X16,
    };
    let mut asm = Assembler::new();
    let nop = Instruction::new(Mnemonic::Nop, AddressingMode::Implied, Operand::None);
    asm.emit(nop.clone()).data(vec![0xea]).emit(nop);
    let program = asm
        .assemble(CodeLocation::new(0x81, 0x8000), CpuMode::NATIVE_M16_X16)
        .unwrap();
    let spans = program.instruction_spans();
    assert_eq!(program.bytes(), [0xea; 3]);
    assert!(TypedSource::<W65C816M16X16>::from_run(program.bytes(), spans).is_err());
    let map = |pc: &CodeLocation, byte| {
        if pc.bank() != 0x81 {
            return None;
        }
        usize::from(pc.program_counter().checked_sub(0x8000)?).checked_add(byte)
    };
    let mut plan = FixedImagePlan::new();
    let all = TypedSource::<W65C816M16X16>::from_spans(program.bytes(), spans);
    assert!(
        plan.code(site("first", 0, &[0; 3]), "first", all, map)
            .is_err()
    );
    for (id, span) in [("first", &spans[0]), ("last", &spans[1])] {
        let run =
            TypedSource::<W65C816M16X16>::from_run(program.bytes(), std::slice::from_ref(span))
                .unwrap();
        plan.code(site(id, span.offset, &[0]), id, run, map)
            .unwrap();
    }
    plan.data(site("literal", 1, &[0]), &[0xea]).unwrap();
    assert_eq!(plan.apply(&[0; 3]).unwrap(), [0xea; 3]);
}

#[test]
fn retained_bytes_stand_alone_and_cannot_be_truncated() {
    let mut plan = FixedImagePlan::new();
    assert!(plan.protect_bytes("caller", "empty", 0, &[]).is_err());
    plan.protect_bytes("caller", "return", 1, &[0, 9]).unwrap();
    assert_eq!(plan.apply(&[1, 0, 9]).unwrap(), [1, 0, 9]);
    plan.audit(&[2, 0, 9], &[2, 0, 9]).unwrap();
    for stale in [&[0, 0][..], &[0, 0, 0]] {
        assert!(plan.apply(stale).is_err());
        assert!(plan.audit(stale, stale).is_err());
    }
}

#[test]
fn a_fragment_needs_aligned_pcs_and_a_representable_image_extent() {
    assert!(TypedSource::<Sh2>::encode([Sh::Nop], |_| Some(1)).is_err());
    let source = TypedSource::<Sh2>::encode([Sh::Nop], |_| Some(0x1000)).unwrap();
    assert!(
        source
            .check_placement(usize::MAX - 1, |_, _| panic!("overflow precedes mapping"))
            .is_err()
    );
    assert!(source.check_placement(0, |_, _| Some(0)).is_err());
}
