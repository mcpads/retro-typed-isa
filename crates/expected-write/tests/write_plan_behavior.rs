use std::ops::Range;

use expected_write::{
    DecodedInstruction, ExpectedWrite, ImageRegion, MachineCodeCheck, MachineCodeProvenance,
    MachineCodeVerifier, MachineCodeVerifierError, RegionKind, ResizePlan, ResolvedMachineCode,
    WriteIntent, WritePlan, WritePlanError,
};

fn region(id: &str, range: Range<usize>, kind: RegionKind) -> ImageRegion {
    ImageRegion {
        id: id.to_owned(),
        range,
        kind,
        reason: "behavior fixture".to_owned(),
    }
}

fn write(
    id: &str,
    owner: &str,
    offset: usize,
    expected_original: &[u8],
    replacement: &[u8],
    intent: WriteIntent,
) -> ExpectedWrite {
    ExpectedWrite {
        id: id.to_owned(),
        owner: owner.to_owned(),
        purpose: "behavior fixture".to_owned(),
        offset,
        expected_original: expected_original.to_vec(),
        replacement: replacement.to_vec(),
        intent,
    }
}

fn data_plan() -> WritePlan {
    WritePlan::new()
        .region(region("data", 1..3, RegionKind::Data))
        .write(write(
            "text",
            "layout",
            1,
            &[1, 2],
            &[8, 9],
            WriteIntent::Data,
        ))
}

#[test]
fn apply_accepts_only_the_owned_change() {
    let baseline = [0, 1, 2, 3];
    let output = data_plan().apply(&baseline, None).unwrap();
    assert_eq!(output, [0, 8, 9, 3]);
    data_plan().audit(&baseline, &output, None).unwrap();
}

#[test]
fn write_may_occupy_only_part_of_a_larger_target_region() {
    let baseline = [0, 1, 2, 3];
    let plan = WritePlan::new()
        .region(region("larger-target", 0..4, RegionKind::Data))
        .write(write(
            "single-byte",
            "layout",
            1,
            &[1],
            &[9],
            WriteIntent::Data,
        ));

    assert_eq!(plan.apply(&baseline, None).unwrap(), [0, 9, 2, 3]);
}

#[test]
fn grown_write_requires_original_bytes_only_for_its_existing_overlap() {
    let baseline = [0, 1, 2];
    let plan = WritePlan::new()
        .resize(ResizePlan {
            owner: "layout".to_owned(),
            purpose: "extend final write".to_owned(),
            expected_input_len: 3,
            output_len: 5,
        })
        .region(region("tail", 2..5, RegionKind::Data))
        .write(write(
            "straddled-tail",
            "layout",
            2,
            &[2],
            &[8, 9, 10],
            WriteIntent::Data,
        ));

    assert_eq!(plan.apply(&baseline, None).unwrap(), [0, 1, 8, 9, 10]);
}

#[test]
fn original_mismatch_fails_before_writing() {
    let baseline = [0, 7, 2, 3];
    assert!(matches!(
        data_plan().apply(&baseline, None),
        Err(WritePlanError::OriginalBytesMismatch { write_id }) if write_id == "text"
    ));
}

#[test]
fn owners_cannot_overlap() {
    let baseline = [0, 1, 2, 3];
    let plan = data_plan().write(write(
        "second",
        "checksum",
        2,
        &[2],
        &[7],
        WriteIntent::Data,
    ));
    assert!(matches!(
        plan.apply(&baseline, None),
        Err(WritePlanError::OverlappingWrites { first_owner, second_owner, .. })
            if first_owner == "layout" && second_owner == "checksum"
    ));
}

#[test]
fn identical_writes_still_conflict_for_the_same_owner() {
    let baseline = [0, 1, 2, 3];
    let plan = data_plan().write(write(
        "duplicate-location",
        "layout",
        1,
        &[1, 2],
        &[8, 9],
        WriteIntent::Data,
    ));

    assert!(matches!(
        plan.apply(&baseline, None),
        Err(WritePlanError::OverlappingWrites {
            first_owner,
            second_owner,
            ..
        }) if first_owner == "layout" && second_owner == "layout"
    ));
}

#[test]
fn protected_ranges_and_untracked_diffs_fail_closed() {
    let baseline = [0, 1, 2, 3];
    let protected = WritePlan::new()
        .region(region("header", 0..2, RegionKind::Protected))
        .write(write(
            "header-edit",
            "layout",
            0,
            &[0],
            &[9],
            WriteIntent::Data,
        ));
    assert!(matches!(
        protected.apply(&baseline, None),
        Err(WritePlanError::ProtectedRegionWrite { .. })
    ));

    let mut output = data_plan().apply(&baseline, None).unwrap();
    output[3] = 4;
    assert_eq!(
        data_plan().audit(&baseline, &output, None),
        Err(WritePlanError::UntrackedFinalDiff { offset: 3 })
    );
}

#[test]
fn every_grown_byte_needs_an_owner_and_no_original_precondition() {
    let baseline = [0, 1];
    let resize = ResizePlan {
        owner: "rom-layout".to_owned(),
        purpose: "append bank".to_owned(),
        expected_input_len: 2,
        output_len: 4,
    };
    let incomplete = WritePlan::new()
        .resize(resize.clone())
        .region(region("new-bank", 2..4, RegionKind::Data))
        .write(write(
            "first-grown-byte",
            "rom-layout",
            2,
            &[],
            &[8],
            WriteIntent::Data,
        ));
    assert_eq!(
        incomplete.apply(&baseline, None),
        Err(WritePlanError::UnownedGrownByte { offset: 3 })
    );

    let complete = WritePlan::new()
        .resize(resize)
        .region(region("new-bank", 2..4, RegionKind::Data))
        .write(write(
            "new-bank-bytes",
            "rom-layout",
            2,
            &[],
            &[8, 9],
            WriteIntent::Data,
        ));
    assert_eq!(complete.apply(&baseline, None).unwrap(), [0, 1, 8, 9]);
}

#[test]
fn unordered_owners_cover_growth_and_only_unwritten_gaps_accept_original_bytes() {
    let baseline = [0; 8];
    let mut plan = WritePlan::new()
        .resize(ResizePlan {
            owner: "layout".into(),
            purpose: "append bytes".into(),
            expected_input_len: 8,
            output_len: 12,
        })
        .region(region("tail", 6..12, RegionKind::Data))
        .region(region("front", 0..6, RegionKind::Data))
        .write(write("last", "a", 10, &[], &[4, 5], WriteIntent::Data))
        .write(write("first", "b", 1, &[0], &[1], WriteIntent::Data))
        .write(write("straddle", "a", 7, &[0], &[2, 3], WriteIntent::Data));
    assert_eq!(
        plan.apply(&baseline, None),
        Err(WritePlanError::UnownedGrownByte { offset: 9 })
    );

    plan = plan.write(write("between", "a", 9, &[], &[9], WriteIntent::Data));
    let expected = [0, 1, 0, 0, 0, 0, 0, 2, 3, 9, 4, 5];
    assert_eq!(plan.apply(&baseline, None).unwrap(), expected);
    for offset in [0, 2, 6] {
        let mut output = expected;
        output[offset] = 6;
        assert_eq!(
            plan.audit(&baseline, &output, None),
            Err(WritePlanError::UntrackedFinalDiff { offset })
        );
    }
    let mut output = expected;
    output[11] = 6;
    assert_eq!(
        plan.audit(&baseline, &output, None),
        Err(WritePlanError::PlannedBytesMismatch {
            write_id: "last".into()
        })
    );
}

#[test]
fn overlapping_ranges_report_the_first_declared_conflict_in_any_address_order() {
    let baseline = [0; 8];
    let regions = WritePlan::new()
        .region(region("first", 2..3, RegionKind::Data))
        .region(region("last", 6..7, RegionKind::Data))
        .region(region("middle", 4..5, RegionKind::Data))
        .region(region("both", 1..6, RegionKind::Data));
    assert_eq!(
        regions.apply(&baseline, None),
        Err(WritePlanError::OverlappingRegions {
            first_id: "first".into(),
            second_id: "both".into(),
        })
    );
    let writes = WritePlan::new()
        .region(region("all", 0..8, RegionKind::Data))
        .write(write("first", "a", 5, &[0], &[1], WriteIntent::Data))
        .write(write("second", "b", 2, &[0], &[2], WriteIntent::Data))
        .write(write("third", "c", 6, &[0], &[3], WriteIntent::Data))
        .write(write("all", "d", 1, &[0; 6], &[4; 6], WriteIntent::Data));
    assert!(matches!(writes.apply(&baseline, None),
        Err(WritePlanError::OverlappingWrites {first_id, second_id, ..})
        if first_id == "first" && second_id == "all"));
}

#[test]
fn adjacent_regions_cannot_share_a_write_and_a_shrink_audits_the_retained_suffix() {
    let baseline = [0; 8];
    let plan = WritePlan::new()
        .resize(ResizePlan {
            owner: "a".into(),
            purpose: "shorten".into(),
            expected_input_len: 8,
            output_len: 6,
        })
        .region(region("right", 3..6, RegionKind::Data))
        .region(region("left", 0..3, RegionKind::Data))
        .write(write("allowed", "a", 1, &[0], &[1], WriteIntent::Data));
    let mut output = plan.apply(&baseline, None).unwrap();
    output[5] = 1;
    assert_eq!(
        plan.audit(&baseline, &output, None),
        Err(WritePlanError::UntrackedFinalDiff { offset: 5 })
    );
    let crossing = plan.write(write("cross", "b", 2, &[0, 0], &[2, 2], WriteIntent::Data));
    assert_eq!(
        crossing.apply(&baseline, None),
        Err(WritePlanError::WriteRegionOwnership {
            write_id: "cross".into(),
            containing_regions: 0
        })
    );
}

#[derive(Clone, Copy)]
enum VerificationFault {
    None,
    Source,
    Gap,
    DecodeTail,
    Reassembly,
}

struct FixtureVerifier(VerificationFault);

impl MachineCodeVerifier for FixtureVerifier {
    fn assemble_source(
        &self,
        _check: &MachineCodeCheck<'_>,
    ) -> Result<Vec<u8>, MachineCodeVerifierError> {
        Ok(self.0.assembled_bytes().to_vec())
    }

    fn disassemble(
        &self,
        check: &MachineCodeCheck<'_>,
    ) -> Result<Vec<DecodedInstruction>, MachineCodeVerifierError> {
        self.0.decode(&check.write.replacement)
    }

    fn assemble_decoded(
        &self,
        check: &MachineCodeCheck<'_>,
        instructions: &[DecodedInstruction],
    ) -> Result<Vec<u8>, MachineCodeVerifierError> {
        self.0.reassemble(&check.write.replacement, instructions)
    }
}

struct PinnedVerifier(VerificationFault);

impl MachineCodeVerifier for PinnedVerifier {
    fn pin_source(
        &self,
        _check: &MachineCodeCheck<'_>,
    ) -> Result<Option<Box<dyn ResolvedMachineCode + '_>>, MachineCodeVerifierError> {
        Ok(Some(Box::new(self.0)))
    }
}

impl ResolvedMachineCode for VerificationFault {
    fn assembled_bytes(&self) -> &[u8] {
        match self {
            VerificationFault::Source => &[0x90, 0xcc],
            _ => &[0x90, 0xc3],
        }
    }

    fn decode(
        &self,
        _replacement: &[u8],
    ) -> Result<Vec<DecodedInstruction>, MachineCodeVerifierError> {
        let second_offset = match self {
            VerificationFault::Gap => 2,
            _ => 1,
        };
        let second_len = match self {
            VerificationFault::DecodeTail => 0,
            _ => 1,
        };
        Ok(vec![
            DecodedInstruction {
                offset: 0,
                len: 1,
                canonical: "nop".to_owned(),
            },
            DecodedInstruction {
                offset: second_offset,
                len: second_len,
                canonical: "ret".to_owned(),
            },
        ])
    }

    fn reassemble(
        &self,
        _replacement: &[u8],
        _instructions: &[DecodedInstruction],
    ) -> Result<Vec<u8>, MachineCodeVerifierError> {
        Ok(match self {
            VerificationFault::Reassembly => vec![0x90, 0xcc],
            _ => vec![0x90, 0xc3],
        })
    }
}

fn machine_code_plan() -> WritePlan {
    WritePlan::new()
        .region(region("code", 0..2, RegionKind::MachineCode))
        .write(write(
            "hook",
            "renderer-hook",
            0,
            &[0, 1],
            &[0x90, 0xc3],
            WriteIntent::MachineCode(MachineCodeProvenance {
                assembly_source_id: "hook-body".to_owned(),
                isa_profile_id: "fixture-isa".to_owned(),
            }),
        ))
}

#[test]
fn machine_code_requires_source_decode_and_reassembly_agreement() {
    check_verification(FixtureVerifier);
    check_verification(PinnedVerifier);
}

fn check_verification<V: MachineCodeVerifier>(verifier: fn(VerificationFault) -> V) {
    let baseline = [0, 1];
    machine_code_plan()
        .apply(&baseline, Some(&verifier(VerificationFault::None)))
        .unwrap();

    assert!(matches!(
        machine_code_plan().apply(&baseline, None),
        Err(WritePlanError::MachineCodeVerifierMissing { .. })
    ));
    assert!(matches!(
        machine_code_plan().apply(&baseline, Some(&verifier(VerificationFault::Source))),
        Err(WritePlanError::AssembledSourceMismatch { .. })
    ));
    assert!(matches!(
        machine_code_plan().apply(&baseline, Some(&verifier(VerificationFault::Gap))),
        Err(WritePlanError::DecodedInstructionGap { .. })
    ));
    assert!(matches!(
        machine_code_plan().apply(&baseline, Some(&verifier(VerificationFault::DecodeTail))),
        Err(WritePlanError::EmptyDecodedInstruction { .. })
    ));
    assert!(matches!(
        machine_code_plan().apply(&baseline, Some(&verifier(VerificationFault::Reassembly))),
        Err(WritePlanError::DecodedReassemblyMismatch { .. })
    ));
}
