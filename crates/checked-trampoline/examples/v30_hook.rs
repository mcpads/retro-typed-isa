//! Add a column-count output to a synthetic V30 routine.
use checked_trampoline::Hook;
use expected_write::{
    ExpectedWrite, ImageRegion, MachineCodeProvenance, MachineCodeVerifierError, RegionKind,
    WriteIntent, WritePlan,
};
use v30::{
    AnalysisPoint, CodeLocation, Instruction, InterruptState, Location, Operand, Register16, V30,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SOURCE: [u8; 3] = [0xb8, 8, 0]; // MOV AX,8
const CAVE: usize = 32;

fn patch(image: &[u8]) -> Result<Vec<u8>> {
    let point =
        |off| AnalysisPoint::new(CodeLocation { seg: 0x1000, off }, InterruptState::Enabled);
    // A single segment maps directly to the fixture, with no other callers.
    let checked = Hook::<V30> {
        entry: point(0),
        trampoline: point(CAVE as u16),
        original: &SOURCE,
        free: &[0xff; 16],
        payload: &[Instruction::Mov {
            dest: Operand::Reg16(Register16::CX),
            src: Operand::Imm16(40),
        }],
        outputs: &[Location::Register16(Register16::CX)],
        stack_budget: 2,
        entries: &[],
        retained: &[],
    }
    .check(|p| p.linear() & 0xfffff, |_| None)?;
    let verifier = v30::ExpectedWriteVerifier::new(|id: &str| match id {
        "site" => Ok(checked.site.clone()),
        "body" => Ok(checked.body.clone()),
        _ => Err(MachineCodeVerifierError::new("unknown assembly")),
    });
    let mut plan = WritePlan::new();
    for (id, offset, before, after) in [
        ("site", 0, checked.original, checked.site.bytes()),
        ("body", CAVE, checked.displaced_free, checked.body.bytes()),
    ] {
        plan = plan
            .region(ImageRegion {
                id: id.into(),
                range: offset..offset + before.len(),
                kind: RegionKind::MachineCode,
                reason: "layout hook".into(),
            })
            .write(ExpectedWrite {
                id: id.into(),
                owner: id.into(),
                offset,
                expected_original: before.to_vec(),
                replacement: after.to_vec(),
                purpose: "set columns before replaying width".into(),
                intent: WriteIntent::MachineCode(MachineCodeProvenance {
                    assembly_source_id: id.into(),
                    isa_profile_id: v30::PROFILE_ID.into(),
                }),
            });
    }
    Ok(plan.apply(image, Some(&verifier))?)
}

fn fixture() -> Vec<u8> {
    let mut image = vec![0xff; CAVE + 16];
    image[..3].copy_from_slice(&SOURCE);
    image[3] = 0x90;
    image
}

fn main() -> Result<()> {
    let image = patch(&fixture())?;
    println!(
        "Call {:02x?}, body {:02x?}",
        &image[..3],
        &image[CAVE..CAVE + 7]
    );
    Ok(())
}

#[test]
fn both_original_windows_are_required() -> Result<()> {
    let mut expected = fixture();
    expected[..3].copy_from_slice(&[0xe8, 29, 0]);
    expected[CAVE..CAVE + 7].copy_from_slice(&[0xb9, 40, 0, 0xb8, 8, 0, 0xc3]);
    assert_eq!(patch(&fixture())?, expected);
    for offset in [1, CAVE + 6] {
        let mut changed = fixture();
        changed[offset] ^= 1;
        assert!(patch(&changed).is_err());
    }
    Ok(())
}
