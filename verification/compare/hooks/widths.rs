//! W65C816 program writes. Check file coverage, each machine-code
//! profile, prefix lengths on growth and the actual source registry.
use super::Rows;
use expected_write::{
    ImageRegion, RegionKind, ResizePlan, TypedSource, TypedSources, WriteIntent, WritePlan,
    WriteSite,
};
use w65c816::{
    AddressingMode as A, AssembledProgram, Assembler, CodeLocation, CpuMode, Instruction,
    Mnemonic as M, Operand as O, W65C816M16X16, bind_program_writes,
};

const ENTRY: CodeLocation = CodeLocation::new(0x89, 0x8000);

fn program(entry: u32, choices: u32) -> AssembledProgram {
    let mut asm = Assembler::new();
    let mut widths = entry;
    for (i, mask) in [2, 1, 3].into_iter().enumerate() {
        let change = if choices & (1 << i) != 0 {
            widths |= mask;
            M::Sep
        } else {
            widths &= !mask;
            M::Rep
        };
        asm.emit(Instruction::new(
            change,
            A::ImmediateByte,
            O::Byte((16 * mask) as u8),
        ));
        for (flag, op, value) in [(2, M::Lda, 0x2211), (1, M::Ldx, 0x4433)] {
            let arg = if widths & flag != 0 {
                O::Byte(value as u8)
            } else {
                O::Word(value)
            };
            asm.emit(Instruction::new(op, A::Immediate, arg));
        }
    }
    let mode = [
        CpuMode::NATIVE_M16_X16,
        CpuMode::NATIVE_M16_X8,
        CpuMode::NATIVE_M8_X16,
        CpuMode::NATIVE_M8_X8,
    ];
    asm.assemble(ENTRY, mode[entry as usize]).unwrap()
}

fn site(expected_original: &[u8]) -> WriteSite<'_> {
    WriteSite {
        id: "install",
        offset: 1,
        expected_original,
        owner: "owner",
        purpose: "width changes",
    }
}
fn offset(pc: &CodeLocation, index: usize) -> Option<usize> {
    (pc.bank() == 0x89).then(|| usize::from(pc.program_counter() - 0x8000) + index + 1)
}

fn bind(program: &AssembledProgram, available: usize) -> Vec<u32> {
    let original = (0..=available as u8).collect::<Vec<_>>();
    let mut sources = TypedSources::new();
    let writes = bind_program_writes(
        &mut sources,
        "code",
        site(&original[1..]),
        "fx",
        program,
        offset,
    )
    .unwrap();
    let mut image = vec![original[0]];
    image.extend(program.bytes());
    let mut out = vec![program.bytes().len() as u32, writes.len() as u32];
    out.extend(program.bytes().iter().copied().map(u32::from));
    for w in &writes {
        let WriteIntent::MachineCode(p) = &w.intent else {
            panic!("code source required")
        };
        let start = w.offset - 1;
        let end = start + w.replacement.len();
        assert_eq!(w.replacement, program.bytes()[start..end]);
        assert_eq!(
            w.expected_original,
            original
                .iter()
                .skip(w.offset)
                .take(w.replacement.len())
                .copied()
                .collect::<Vec<_>>()
        );
        assert_eq!(w.id, format!("install+{start:x}"));
        assert_eq!(p.assembly_source_id, format!("fx+{start:x}"));
        let mode = match p.isa_profile_id.as_str() {
            "w65c816-m16-x16" => 0,
            "w65c816-m16-x8" => 1,
            "w65c816-m8-x16" => 2,
            "w65c816-m8-x8" => 3,
            _ => panic!("unknown width profile"),
        };
        out.extend([
            start as u32,
            end as u32,
            mode,
            w.expected_original.len() as u32,
        ]);
    }
    let mut plan = WritePlan::new().region(ImageRegion {
        id: "code".into(),
        range: 1..image.len(),
        kind: RegionKind::MachineCode,
        reason: "typed routine".into(),
    });
    if original.len() != image.len() {
        plan = plan.resize(ResizePlan {
            owner: "owner".into(),
            purpose: "grow routine".into(),
            expected_input_len: original.len(),
            output_len: image.len(),
        });
    }
    plan.writes = writes;
    plan.check_source_inventory(sources.source_ids()).unwrap();
    assert_eq!(plan.apply(&original, Some(&sources)).unwrap(), image);
    plan.audit(&original, &image, Some(&sources)).unwrap();
    if available > 0 {
        let mut stale = original.clone();
        stale[available] ^= 1;
        assert!(plan.apply(&stale, Some(&sources)).is_err());
        assert!(plan.audit(&stale, &image, Some(&sources)).is_err());
    }
    for w in &plan.writes {
        let mut changed = image.clone();
        changed[w.offset + w.replacement.len() - 1] ^= 1;
        assert!(plan.audit(&original, &changed, Some(&sources)).is_err());
    }
    out
}

fn atomic(program: &AssembledProgram) {
    let mut control = TypedSources::new();
    bind_program_writes(&mut control, "code", site(&[]), "fx", program, offset).unwrap();
    // Drop each mapped byte once. Even a failure on the final instruction
    // must leave all IDs available for the very next binding.
    for missing in 1..=program.bytes().len() {
        let mut registry = TypedSources::new();
        let before = |p: &CodeLocation, j| offset(p, j).filter(|i| *i != missing);
        let bind = bind_program_writes(&mut registry, "code", site(&[]), "fx", program, before);
        assert!(bind.is_err(), "missing file byte {missing}");
        assert!(
            registry.source_ids().next().is_none(),
            "partial registration"
        );
        bind_program_writes(&mut registry, "code", site(&[]), "fx", program, offset).unwrap();
        assert!(registry.source_ids().eq(control.source_ids()));
    }

    let nop = Assembler::new()
        .emit(Instruction::new(M::Nop, A::Implied, O::None))
        .assemble(ENTRY, CpuMode::NATIVE_M16_X16)
        .unwrap();
    let first =
        TypedSource::<W65C816M16X16>::from_run(nop.bytes(), nop.instruction_spans()).unwrap();
    for id in control.source_ids() {
        let mut registry = TypedSources::new();
        let pinned = registry
            .bind("prior", site(&[0]), id, first.clone(), offset)
            .unwrap();
        let plan = WritePlan::new()
            .region(ImageRegion {
                id: "prior".into(),
                range: 1..2,
                kind: RegionKind::MachineCode,
                reason: "prior binding".into(),
            })
            .write(pinned);
        assert!(
            bind_program_writes(&mut registry, "code", site(&[]), "fx", program, offset).is_err()
        );
        assert!(
            registry.source_ids().eq([id]),
            "registry changed on collision"
        );
        assert_eq!(plan.apply(&[0, 0], Some(&registry)).unwrap(), [0, 0xea]);
        bind_program_writes(&mut registry, "code", site(&[]), "retry", program, offset).unwrap();
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for entry in 0..4 {
        for choices in 0..8 {
            let p = program(entry, choices);
            atomic(&p);
            for available in 0..=p.bytes().len() {
                rows.check(
                    "width-runs",
                    &[entry, choices, available as u32],
                    bind(&p, available),
                );
            }
        }
    }
}
