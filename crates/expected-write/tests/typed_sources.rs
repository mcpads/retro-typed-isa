use expected_write::{
    ImageRegion, MachineCodeVerifier, RegionKind, ResizePlan, ResolvedMachineCode, TypedSource,
    TypedSources, WriteIntent, WritePlan, WriteSite, mapped_verifier,
};
use z80::{Assembler, Instruction, Z80};

fn shared_region() -> (TypedSources, WritePlan) {
    let program = Assembler::new()
        .emit(Instruction::Nop)
        .emit(Instruction::Nop)
        .assemble(0x1000)
        .unwrap();
    let mut sources = TypedSources::new();
    let mut plan = WritePlan::new().region(ImageRegion {
        id: "code".into(),
        range: 1..3,
        kind: RegionKind::MachineCode,
        reason: "two identical instructions".into(),
    });
    for (index, id) in ["left", "right"].into_iter().enumerate() {
        let source = TypedSource::<Z80>::from_run(
            program.bytes(),
            &program.instruction_spans()[index..=index],
        )
        .unwrap()
        .with_formatter(|_| "NOP".into());
        let site = WriteSite {
            id,
            owner: "test",
            purpose: "pad",
            offset: 1 + index,
            expected_original: &[7],
        };
        let write = sources
            .bind("code", site, &format!("asm-{id}"), source, |pc, byte| {
                Some(1 + usize::from(pc.checked_sub(0x1000)?) + byte)
            })
            .unwrap();
        plan.writes.push(write);
    }
    (sources, plan)
}

#[test]
fn exact_inventory_rejects_uninstalled_unknown_and_reused_sources() {
    let (sources, mut plan) = shared_region();
    let check = |plan: &WritePlan| plan.check_source_inventory(sources.source_ids());
    check(&plan).unwrap();
    plan.check_source_inventory(["asm-right", "asm-left"])
        .unwrap();
    assert!(plan.check_source_inventory(["asm-left"]).is_err());
    assert!(
        plan.check_source_inventory(["asm-left", "asm-right", "asm-left"])
            .is_err()
    );
    assert!(
        plan.check_source_inventory(["asm-left", "asm-right", " "])
            .is_err()
    );
    plan.writes[1].intent = plan.writes[0].intent.clone();
    assert!(check(&plan).is_err());
    plan.writes[1].intent = WriteIntent::Data;
    assert!(check(&plan).is_err());
    plan.check_source_inventory(["asm-left"]).unwrap();
    plan.writes.clear();
    assert!(check(&plan).is_err());
    plan.check_source_inventory([]).unwrap();
}

#[test]
fn source_identifiers_select_independent_windows_at_the_same_cpu_address() {
    let (_, mut plan) = shared_region();
    let code = Assembler::new()
        .emit(Instruction::Nop)
        .assemble(0x8000)
        .unwrap();
    let verifier = mapped_verifier(
        |_| {
            Ok(TypedSource::<Z80>::from_spans(
                code.bytes(),
                code.instruction_spans(),
            ))
        },
        |id, pc, byte| match (id, *pc, byte) {
            ("asm-left", 0x8000, 0) => Some(1),
            ("asm-right", 0x8000, 0) => Some(2),
            _ => None,
        },
    );
    let input = [1, 7, 7];
    let output = [1, 0, 0];
    assert_eq!(plan.apply(&input, Some(&verifier)).unwrap(), output);
    plan.writes[0].offset = 2;
    plan.writes[1].offset = 1;
    assert!(plan.apply(&input, Some(&verifier)).is_err());
    assert!(plan.audit(&input, &output, Some(&verifier)).is_err());
}

#[test]
fn identical_bytes_cannot_exchange_writes_sources_profiles_or_regions() {
    let (sources, plan) = shared_region();
    let input = [1, 7, 7];
    let output = [1, 0, 0];
    assert_eq!(plan.apply(&input, Some(&sources)).unwrap(), output);
    plan.audit(&input, &output, Some(&sources)).unwrap();
    let reject = |plan: WritePlan| {
        assert!(plan.apply(&input, Some(&sources)).is_err());
        assert!(plan.audit(&input, &output, Some(&sources)).is_err());
    };
    let mut moved = plan.clone();
    moved.writes[0].offset = 2;
    moved.writes[1].offset = 1;
    reject(moved);
    let mut renamed = plan.clone();
    renamed.writes[1].id = "sibling".into();
    reject(renamed);
    let mut swapped = plan.clone();
    swapped.writes[0].intent = swapped.writes[1].intent.clone();
    reject(swapped);
    let mut wrong = plan.clone();
    let WriteIntent::MachineCode(p) = &mut wrong.writes[0].intent else {
        unreachable!()
    };
    p.isa_profile_id = "another-mode".into();
    reject(wrong);
    let mut changed = plan.clone();
    changed.regions[0].id = "other".into();
    reject(changed);
    let mut forged = plan.clone();
    forged.writes[0].expected_original = vec![8];
    assert!(forged.apply(&[1, 8, 7], Some(&sources)).is_err());
    let write = &plan.writes[1];
    let WriteIntent::MachineCode(provenance) = &write.intent else {
        unreachable!()
    };
    let check = expected_write::MachineCodeCheck {
        baseline: &input,
        region: &plan.regions[0],
        write,
        provenance,
    };
    let records = sources.disassemble(&check).unwrap();
    assert_eq!(records[0].canonical, "NOP");
    assert_eq!(records[0].offset, 0);
}

#[test]
fn a_run_preserves_its_absolute_pc_and_can_extend_the_input() {
    let p = Assembler::new()
        .emit(Instruction::Nop)
        .emit(Instruction::Jp(0x8123))
        .assemble(0x8123)
        .unwrap();
    let src = TypedSource::<Z80>::from_run(p.bytes(), &p.instruction_spans()[1..]).unwrap();
    assert_eq!(src.bytes(), [0xc3, 0x23, 0x81]);
    let mut registry = TypedSources::new();
    let write = registry
        .bind(
            "extension",
            WriteSite {
                id: "jump",
                owner: "loader",
                purpose: "install jump",
                offset: 1,
                expected_original: &[0],
            },
            "asm",
            src,
            |pc, byte| (*pc == 0x8124).then_some(1 + byte),
        )
        .unwrap();
    let plan = WritePlan::new()
        .resize(ResizePlan {
            owner: "loader".into(),
            purpose: "grow".into(),
            expected_input_len: 2,
            output_len: 4,
        })
        .region(ImageRegion {
            id: "extension".into(),
            range: 1..4,
            kind: RegionKind::MachineCode,
            reason: "room for jump".into(),
        })
        .write(write);
    let out = plan.apply(&[9, 0], Some(&registry)).unwrap();
    assert_eq!(out, [9, 0xc3, 0x23, 0x81]);
    plan.audit(&[9, 0], &out, Some(&registry)).unwrap();
    assert!(
        plan.audit(&[9, 0], &[9, 0xc3, 0x24, 0x81], Some(&registry))
            .is_err()
    );
}

#[test]
fn malformed_subsets_cannot_hide_a_gap_or_wrap_an_offset() {
    let p = Assembler::new()
        .emit(Instruction::Nop)
        .emit(Instruction::Nop)
        .emit(Instruction::Nop)
        .assemble(0x8000)
        .unwrap();
    let mut spans = p.instruction_spans().to_vec();
    assert!(TypedSource::<Z80>::from_run(p.bytes(), &[]).is_err());
    assert!(TypedSource::<Z80>::from_run(&p.bytes()[..2], &spans[1..]).is_err());
    let last = spans[2].clone();
    spans[2].offset = usize::MAX;
    assert!(TypedSource::<Z80>::from_run(p.bytes(), &spans[1..]).is_err());
    spans[2] = last;
    spans.swap(0, 1);
    assert!(TypedSource::<Z80>::from_run(p.bytes(), &spans).is_err());
    spans.remove(0);
    assert!(TypedSource::<Z80>::from_run(p.bytes(), &spans).is_err());
    let source = TypedSource::<Z80>::from_run(p.bytes(), &spans[1..]).unwrap();
    assert_eq!(source.decode(&[0]).unwrap()[0].offset, 0);
}
