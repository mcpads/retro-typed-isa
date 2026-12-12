//! Change a glyph width in a synthetic V30 image with a two-byte column count
//! followed by code. Run with `cargo run -p checked-replacement --example v30_inline`.

use checked_replacement::InlineReplacement;
use expected_write::{
    ExpectedWrite, ImageRegion, MachineCodeProvenance, MachineCodeVerifierError, RegionKind,
    WriteIntent, WritePlan,
};
use typed_isa_core::StaticSemantics;
use v30::{
    AnalysisPoint, AssembledProgram, Assembler, CodeLocation, Condition, EffectiveAddress,
    EffectiveAddressBase, EffectiveAddressDisplacement, ExpectedWriteVerifier, Instruction,
    InterruptState, Location, Operand, OperandSize, Reference, Register8, Register16,
    SegmentRegister, SegmentSelection, V30,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const CODE: CodeLocation = CodeLocation {
    seg: 0x3000,
    off: 0x100,
};
const COLUMNS: u16 = CODE.off - 2;
const HEADER: [u8; 2] = 40_u16.to_le_bytes();

fn layout(asm: &mut Assembler, columns: u16, dest: Register8, width: u8) -> Result<()> {
    let address = EffectiveAddress::new(
        Some(SegmentRegister::CS),
        EffectiveAddressBase::Direct,
        EffectiveAddressDisplacement::Absolute(columns),
        OperandSize::Word,
    )?;
    asm.emit(Instruction::Mov {
        dest: Operand::Reg16(Register16::AX),
        src: Operand::Mem(address),
    })
    .label("width")
    .emit(Instruction::Mov {
        dest: Operand::Reg8(dest),
        src: Operand::Imm8(width),
    });
    Ok(())
}

fn source(branch_target: &str) -> Result<AssembledProgram> {
    let mut asm = Assembler::new();
    asm.emit_branch(Condition::Ne, branch_target)
        .emit(Instruction::Mov {
            dest: Operand::Reg16(Register16::DX),
            src: Operand::Reg16(Register16::BX),
        })
        .label("layout");
    layout(&mut asm, COLUMNS, Register8::CL, 8)?;
    asm.label("resume").emit(Instruction::Mov {
        dest: Operand::Reg8(Register8::BH),
        src: Operand::Reg8(Register8::CH),
    });
    Ok(asm.assemble(CODE)?)
}

fn reference_bytes(reference: &Reference) -> Option<Vec<CodeLocation>> {
    match *reference {
        Reference::Port { .. } => Some(vec![]), // Separate I/O address space.
        Reference::Offset(_) => None,
        Reference::Memory {
            segment,
            offset,
            byte_len,
        } => {
            let seg = match segment {
                SegmentSelection::CurrentCode(seg) => seg,
                SegmentSelection::Zero => 0,
                SegmentSelection::Register(_) => return None,
            };
            (0..byte_len)
                .map(|i| {
                    Some(CodeLocation {
                        seg,
                        off: offset.checked_add(u16::from(i))?,
                    })
                })
                .collect()
        }
    }
}

fn patch(image: &[u8], original: &AssembledProgram, candidate: &Assembler) -> Result<Vec<u8>> {
    // Bind the surrounding instructions and their branch targets to this image.
    let code = image
        .strip_prefix(HEADER.as_slice())
        .filter(|code| *code == original.bytes())
        .ok_or("unexpected input image")?;
    let label = |name| {
        original
            .resolved_labels()
            .iter()
            .find(|l| l.name == name)
            .ok_or("missing label")
    };
    let start = label("layout")?;
    let code_range = start.offset..label("resume")?.offset;
    // The single assembled code segment has no mirrors within this image.
    // Check both cuts before omitting the original site from the inventory.
    for span in original.instruction_spans() {
        let end = span.offset + span.bytes.len().get();
        let splits = |cut| span.offset < cut && cut < end;
        if splits(code_range.start) || splits(code_range.end) {
            return Err("site cuts through an instruction".into());
        }
    }
    let file_offset = HEADER.len() + code_range.start;
    let assembled = candidate.assemble(start.location)?;
    let point = |location| AnalysisPoint::new(location, InterruptState::Enabled);
    let retained = V30::analyze_sequence(
        original
            .instruction_spans()
            .iter()
            .filter(|span| !code_range.contains(&span.offset))
            .map(|span| (point(span.location), &span.instruction)),
    )?;
    let site = InlineReplacement::<V30> {
        original: &code[code_range],
        replacement: assembled.bytes(),
        spans: assembled.instruction_spans(),
        protected: &[Location::Register8(Register8::CH)], // Live at resume.
        entries: &[point(start.location)],
        retained: &[&retained],
    };
    let checked = site.check(
        |offset| {
            Some(point(CodeLocation {
                seg: start.location.seg,
                off: start
                    .location
                    .off
                    .checked_add(u16::try_from(offset).ok()?)?,
            }))
        },
        |location| location.linear() & 0x000f_ffff, // Fixture's 20-bit physical bus.
        reference_bytes,
    )?;

    let verifier = ExpectedWriteVerifier::new(|id: &str| match id {
        "layout" => Ok(assembled.clone()),
        _ => Err(MachineCodeVerifierError::new("unknown assembly source")),
    });
    let plan = WritePlan::new()
        .region(ImageRegion {
            id: "layout".into(),
            range: file_offset..file_offset + checked.original().len(),
            kind: RegionKind::MachineCode,
            reason: "fixed-size inline layout routine".into(),
        })
        .write(ExpectedWrite {
            id: "glyph-width".into(),
            owner: "layout".into(),
            purpose: "use narrower glyphs".into(),
            offset: file_offset,
            expected_original: checked.original().to_vec(),
            replacement: checked.replacement().to_vec(),
            intent: WriteIntent::MachineCode(MachineCodeProvenance {
                assembly_source_id: "layout".into(),
                isa_profile_id: v30::PROFILE_ID.into(),
            }),
        });
    Ok(plan.apply(image, Some(&verifier))?)
}

fn main() -> Result<()> {
    let original = source("layout")?;
    let image = [HEADER.as_slice(), original.bytes()].concat();
    let mut candidate = Assembler::new();
    layout(&mut candidate, COLUMNS, Register8::CL, 6)?;
    let patched = patch(&image, &original, &candidate)?;
    for (offset, (before, after)) in image.iter().zip(&patched).enumerate() {
        if before != after {
            println!("Glyph width changed from {before} to {after} at file offset {offset:#x}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use checked_replacement::CheckError;

    #[test]
    fn only_the_inline_width_changes() -> Result<()> {
        let original = source("layout")?;
        let mut image = [HEADER.as_slice(), original.bytes()].concat();
        let mut candidate = Assembler::new();
        layout(&mut candidate, COLUMNS, Register8::CL, 6)?;
        let patched = patch(&image, &original, &candidate)?;
        let mut expected = image.clone();
        let resume = original.label_location("resume").unwrap();
        expected[HEADER.len() + usize::from(resume.off - CODE.off) - 1] = 6;
        assert_eq!(patched, expected);

        // A changed retained branch invalidates the input before any write.
        image[HEADER.len() + 1] ^= 1;
        assert!(patch(&image, &original, &candidate).is_err());
        Ok(())
    }

    #[test]
    fn rejects_a_clobber_interior_entry_or_changed_load() -> Result<()> {
        let refusal = |branch, columns, dest| -> Result<CheckError> {
            let original = source(branch)?;
            let image = [HEADER.as_slice(), original.bytes()].concat();
            let mut candidate = Assembler::new();
            layout(&mut candidate, columns, dest, 6)?;
            Ok(*patch(&image, &original, &candidate)
                .unwrap_err()
                .downcast::<CheckError>()?)
        };
        assert!(matches!(
            refusal("layout", COLUMNS, Register8::CH)?,
            CheckError::Clobber { .. }
        ));
        assert!(matches!(
            refusal("width", COLUMNS, Register8::CL)?,
            CheckError::Incoming { .. }
        ));
        assert!(matches!(
            refusal("layout", COLUMNS + 1, Register8::CL)?,
            CheckError::ChangedReferences
        ));
        Ok(())
    }
}
