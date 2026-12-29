//! Compare label locations and the complete assembled stream. All four
//! labels are executable, including the last one.
use super::Rows;
use m68000::{
    Assembler, AssemblerError, BranchKind, BranchSize, CodeLocation, Condition, Instruction,
};

fn size(code: u32) -> BranchSize {
    match code % 3 {
        0 => BranchSize::Byte,
        1 => BranchSize::Word,
        _ => BranchSize::Auto,
    }
}

fn assemble([a, b, c]: [&str; 3], gap: u32, sizes: u32) -> Vec<u32> {
    let mut asm = Assembler::new();
    asm.label("a")
        .branch(BranchKind::Conditional(Condition::NotEqual), size(sizes), a)
        .label("b")
        .branch(BranchKind::Subroutine, size(sizes / 3), b);
    for _ in 0..gap {
        asm.emit(Instruction::Nop);
    }
    asm.label("c")
        .branch(BranchKind::Always, size(sizes / 9), c)
        .emit(Instruction::Nop)
        .emit(Instruction::Nop)
        .label("d")
        .emit(Instruction::Nop);
    const ORIGIN: u32 = 0x10_0040;
    match asm.assemble(CodeLocation::new(ORIGIN)) {
        Ok(program) => {
            let mut result = vec![1];
            for name in ["b", "c", "d"] {
                result.push(program.label_location(name).unwrap().logical_address() - ORIGIN);
            }
            result.extend(program.bytes().iter().copied().map(u32::from));
            result
        }
        Err(AssemblerError::ByteBranchOutOfRange { .. }) => vec![0],
        Err(error) => panic!("unexpected placement error {error:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for (shape, labels) in [["c", "d", "a"], ["b", "c", "b"], ["d", "a", "c"]]
        .into_iter()
        .enumerate()
    {
        for gap in [0, 1, 58, 59, 60, 61, 62, 63, 64] {
            for sizes in 0..27 {
                rows.check(
                    "m68k-branches",
                    &[shape as u32, gap, sizes],
                    assemble(labels, gap, sizes),
                );
            }
        }
    }
}
