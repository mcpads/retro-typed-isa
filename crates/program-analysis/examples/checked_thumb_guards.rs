//! Insert a two-register square before a comparison. Check the old
//! continuation for live scratch storage, then check the new image.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiThumb, Flag, Location, ProcessorMode, Register, ThumbInstruction,
    decode_thumb_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::ScratchError,
    memory::{Image, ImageEntry, Policy},
};

fn place(ops: &[ThumbInstruction]) -> Vec<(u32, ThumbInstruction)> {
    // This example only uses two-byte instructions. Both target and
    // source of BNE move together, so the displacement stays zero.
    ops.iter()
        .enumerate()
        .map(|(i, &op)| (2 * i as u32, op))
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let at = AnalysisPoint::thumb(0, ProcessorMode::Irq);
    let reg = |n| Location::Register(at.register_location(Register::new(n).unwrap()));
    let decode = |word: u16| decode_thumb_bytes(&word.to_le_bytes()).unwrap();
    // CMP r0,#0 / BNE done / STR r2,[r3] / done: MOVS r1,#0 / BX LR
    let original = [0x2800, 0xd100, 0x601a, 0x2100, 0x4770].map(decode);
    let old = RegisterAnalysis::<Arm7TdmiThumb>::analyze(&place(&original), at, &[])?;
    // LSLS r1,r0,#0 / MULS r0,r1,r0. r0 is the intended output.
    // CMP replaces NZCV and both continuations overwrite r1 before use.
    let square = [0x0001, 0x4348].map(decode);
    old.verify_scratch_before(0, &square, &[reg(0)], |_, _| true)?;
    // Inserting after CMP would clobber the Z that BNE needs.
    assert_eq!(
        old.verify_scratch_before(1, &square, &[reg(0)], |_, _| true),
        Err(ScratchError::Live(0, Location::Flag(Flag::Zero)))
    );

    let code = place(&[&square[..], &original[..]].concat());
    let image = Image::<Arm7TdmiThumb>::new(&code).prepare()?;
    let policy = Policy {
        readable: &[],
        writable: &[ByteSpan::new(0x100, 4).unwrap()],
        protected: &[ByteSpan::new(0x103, 1).unwrap()],
    };
    let locations = [reg(0), reg(1), reg(3)];
    let inputs = [(reg(0), 65537), (reg(3), 0x100)];
    let facts = image.verify_guarded(at, &locations, &inputs, &policy)?;
    let paths = facts.guarded();
    assert_eq!(paths.values_after(1, &reg(0)), Some(vec![131073]));
    assert_eq!(paths.branch_taken(3), Some(true));
    let entry = ImageEntry {
        point: at,
        locations: &locations,
        inputs: &inputs,
    };
    image.check_certificate(&entry, &paths.certificate(), &policy)?;

    // 65536 squared wraps to zero. The write reaches the protected byte.
    let wraps = [(reg(0), 65536), (reg(3), 0x100)];
    assert!(
        image
            .verify_guarded(at, &locations, &wraps, &policy)
            .is_err()
    );
    Ok(())
}
