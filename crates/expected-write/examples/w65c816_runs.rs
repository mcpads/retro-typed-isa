//! Append a width-changing routine to a synthetic banked image.
//! Run with `cargo run -p expected-write --example w65c816_runs`.

use expected_write::{
    ImageRegion, RegionKind, ResizePlan, TypedSource, TypedSources, WritePlan, WriteSite,
};
use w65c816::{
    AddressingMode, AssembledProgram, Assembler, CodeLocation, CpuMode, Instruction, Mnemonic,
    Operand, W65C816M8X16, W65C816M16X16, WidthState,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const HEADER: [u8; 2] = [1, 0];
const ENTRY: CodeLocation = CodeLocation::new(0x81, 0x9000);

fn routine() -> Result<AssembledProgram> {
    let mut asm = Assembler::new();
    asm.emit(Instruction::new(
        Mnemonic::Sep,
        AddressingMode::ImmediateByte,
        Operand::Byte(0x20),
    ))
    .emit(Instruction::new(
        Mnemonic::Lda,
        AddressingMode::Immediate,
        Operand::Byte(6),
    ))
    .emit(Instruction::new(
        Mnemonic::Rep,
        AddressingMode::ImmediateByte,
        Operand::Byte(0x20),
    ))
    .emit(Instruction::new(
        Mnemonic::Lda,
        AddressingMode::Immediate,
        Operand::Word(0x1234),
    ));
    Ok(asm.assemble(ENTRY, CpuMode::NATIVE_M16_X16)?)
}

fn image_offset(pc: &CodeLocation, byte: usize) -> Option<usize> {
    if pc.bank() != ENTRY.bank() {
        return None;
    }
    let addr = pc
        .program_counter()
        .checked_add(u16::try_from(byte).ok()?)?;
    Some(HEADER.len() + usize::from(addr.checked_sub(ENTRY.program_counter())?))
}

fn plan(program: &AssembledProgram) -> Result<(WritePlan, TypedSources)> {
    let end = HEADER.len() + program.bytes().len();
    let mut plan = WritePlan::new()
        .resize(ResizePlan {
            owner: "layout".into(),
            purpose: "append code".into(),
            expected_input_len: HEADER.len(),
            output_len: end,
        })
        .region(ImageRegion {
            id: "extension".into(),
            range: HEADER.len()..end,
            kind: RegionKind::MachineCode,
            reason: "one bank of executable code".into(),
        });
    let mut sources = TypedSources::new();
    let mut spans = program.instruction_spans();
    for run in program
        .instruction_modes()
        .chunk_by(|a, b| a.widths() == b.widths())
    {
        let (instructions, rest) = spans.split_at(run.len());
        spans = rest;
        let offset = instructions[0].offset;
        let id = format!("load-{offset}");
        let site = WriteSite {
            id: &id,
            owner: "layout",
            purpose: "load constants",
            offset: HEADER.len() + offset,
            expected_original: &[], // Entirely new bytes.
        };
        let write = match run[0].widths() {
            WidthState::M8_X16 => sources.bind(
                "extension",
                site,
                &id,
                TypedSource::<W65C816M8X16>::from_run(program.bytes(), instructions)?,
                image_offset,
            )?,
            WidthState::M16_X16 => sources.bind(
                "extension",
                site,
                &id,
                TypedSource::<W65C816M16X16>::from_run(program.bytes(), instructions)?,
                image_offset,
            )?,
            _ => return Err("unexpected index width".into()),
        };
        plan.writes.push(write);
    }
    Ok((plan, sources))
}

fn main() -> Result<()> {
    let (plan, sources) = plan(&routine()?)?;
    let output = plan.apply(&HEADER, Some(&sources))?;
    plan.audit(&HEADER, &output, Some(&sources))?;
    println!(
        "{} profile runs, {} new bytes",
        plan.writes.len(),
        output.len() - HEADER.len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use expected_write::ResolvedMachineCode;

    #[test]
    fn transition_instructions_use_the_incoming_width() -> Result<()> {
        let program = routine()?;
        let (plan, sources) = plan(&program)?;
        let output = plan.apply(&HEADER, Some(&sources))?;
        assert_eq!(
            output,
            [1, 0, 0xe2, 0x20, 0xa9, 6, 0xc2, 0x20, 0xa9, 0x34, 0x12]
        );
        assert_eq!(
            plan.writes.iter().map(|w| w.offset).collect::<Vec<_>>(),
            [2, 4, 8]
        );
        let wrong = TypedSource::<W65C816M16X16>::from_run(
            program.bytes(),
            &program.instruction_spans()[1..3],
        )?;
        assert!(wrong.decode(wrong.bytes()).is_err());
        let other_bank = CodeLocation::new(0x80, ENTRY.program_counter());
        assert_eq!(image_offset(&other_bank, 0), None);
        Ok(())
    }
}
