use expected_write::{
    ExpectedWrite, ImageRegion, MachineCodeProvenance, MachineCodeVerifierError, RegionKind,
    TypedSource, WriteIntent, WritePlan, mapped_verifier,
};
use std::cell::Cell;
use z80::{AssembledProgram, Assembler, Instruction, Z80};

fn program(origin: u16) -> AssembledProgram {
    Assembler::new()
        .emit(Instruction::Nop)
        .emit(Instruction::Jp(0x4020))
        .assemble(origin)
        .unwrap()
}

fn plan() -> WritePlan {
    WritePlan::new()
        .region(ImageRegion {
            id: "code".into(),
            range: 1..5,
            kind: RegionKind::MachineCode,
            reason: "entry after a one-byte header".into(),
        })
        .write(ExpectedWrite {
            id: "site".into(),
            owner: "builder".into(),
            purpose: "install an entry".into(),
            offset: 1,
            expected_original: vec![0; 4],
            replacement: vec![0, 0xc3, 0x20, 0x40],
            intent: WriteIntent::MachineCode(MachineCodeProvenance {
                assembly_source_id: "entry".into(),
                isa_profile_id: z80::PROFILE_ID.into(),
            }),
        })
}

fn offset(id: &str, pc: &u16, byte: usize) -> Option<usize> {
    if id != "entry" {
        return None;
    }
    let address = pc.checked_add(u16::try_from(byte).ok()?)?;
    Some(1 + usize::from(address.checked_sub(0x4000)?))
}

fn source(program: &AssembledProgram) -> TypedSource<'_, Z80> {
    TypedSource::from_spans(program.bytes(), program.instruction_spans())
}

const INPUT: [u8; 5] = [9, 0, 0, 0, 0];
const OUTPUT: [u8; 5] = [9, 0, 0xc3, 0x20, 0x40];

#[test]
fn each_operation_resolves_once_and_rechecks_the_mapping() {
    let body = program(0x4000);
    let moved = program(0x4001);
    assert_eq!(body.bytes(), moved.bytes());
    let calls = Cell::new(0);
    let verifier = mapped_verifier(
        |id| {
            assert_eq!(id, "entry");
            calls.set(calls.get() + 1);
            Ok(source(if calls.get() == 1 { &body } else { &moved }))
        },
        offset,
    );
    assert_eq!(plan().apply(&INPUT, Some(&verifier)).unwrap(), OUTPUT);
    assert_eq!(calls.get(), 1);
    assert!(plan().audit(&INPUT, &OUTPUT, Some(&verifier)).is_err());
    assert_eq!(calls.get(), 2);
}

#[test]
fn a_partial_or_discontinuous_mapping_cannot_install_a_matching_program() {
    let body = program(0x4000);
    for wrong in [None, Some(4)] {
        let verifier = mapped_verifier(
            |_| Ok(source(&body)),
            |id, pc, byte| {
                if *pc == 0x4001 && byte == 1 {
                    wrong
                } else {
                    offset(id, pc, byte)
                }
            },
        );
        assert!(plan().apply(&INPUT, Some(&verifier)).is_err());
        assert!(plan().audit(&INPUT, &OUTPUT, Some(&verifier)).is_err());
    }
}

#[test]
fn both_operations_require_the_profile_source_and_assembled_bytes() {
    let body = program(0x4000);
    let verifier = mapped_verifier(
        |id| match id {
            "entry" => Ok(source(&body)),
            _ => Err(MachineCodeVerifierError::new("unknown source")),
        },
        offset,
    );
    plan().audit(&INPUT, &OUTPUT, Some(&verifier)).unwrap();
    let reject = |candidate: WritePlan, output: &[u8]| {
        assert!(candidate.apply(&INPUT, Some(&verifier)).is_err());
        assert!(candidate.audit(&INPUT, output, Some(&verifier)).is_err());
    };
    let mut changed = plan();
    changed.writes[0].replacement[2] ^= 1;
    let mut output = OUTPUT;
    output[3] ^= 1;
    reject(changed, &output);
    for (id, profile) in [("other", z80::PROFILE_ID), ("entry", "other")] {
        let mut wrong = plan();
        wrong.writes[0].intent = WriteIntent::MachineCode(MachineCodeProvenance {
            assembly_source_id: id.into(),
            isa_profile_id: profile.into(),
        });
        reject(wrong, &OUTPUT);
    }
}
