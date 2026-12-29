//! Motorola M68000PRM pp. 4-25–26, 4-55, 4-59–60. Examine complete
//! assignments without using the assembler's displacement or sizing rules.
use m68000::{
    Assembler, AssemblerError, BranchKind, BranchSize, CodeLocation, Condition, Instruction,
};

const LABELS: [&str; 4] = ["a", "b", "c", "exit"];
const ORIGIN: u32 = 0x00ff_fffe;
const KINDS: [BranchKind; 3] = [
    BranchKind::Always,
    BranchKind::Subroutine,
    BranchKind::Conditional(Condition::NotEqual),
];

fn source(gaps: [usize; 3], targets: [usize; 3], sizes: [BranchSize; 3]) -> Assembler {
    let mut asm = Assembler::new();
    for i in 0..3 {
        asm.label(LABELS[i])
            .branch(KINDS[i], sizes[i], LABELS[targets[i]]);
        for _ in 0..gaps[i] {
            asm.emit(Instruction::Nop);
        }
    }
    asm.label("exit").emit(Instruction::Nop);
    asm
}

// Bits select the sites with an extension word. A legal assignment
// must satisfy all three displacements simultaneously.
fn candidate(
    gaps: [usize; 3],
    targets: [usize; 3],
    sizes: [BranchSize; 3],
    mask: u8,
) -> Option<([usize; 4], Vec<u8>)> {
    let long = |i: usize| mask & (1 << i) != 0;
    let mut offsets = [0; 4];
    for i in 0..3 {
        match sizes[i] {
            BranchSize::Byte if long(i) => return None,
            BranchSize::Word if !long(i) => return None,
            _ => {}
        }
        offsets[i + 1] = offsets[i] + 2 * (1 + usize::from(long(i)) + gaps[i]);
    }
    let mut bytes = Vec::new();
    for (i, opcode) in [0x60, 0x61, 0x66].into_iter().enumerate() {
        let d = offsets[targets[i]] as i64 - offsets[i] as i64 - 2;
        bytes.push(opcode);
        if long(i) {
            bytes.push(0);
            bytes.extend(i16::try_from(d).ok()?.to_be_bytes());
        } else {
            if d == 0 {
                return None;
            }
            bytes.push(i8::try_from(d).ok()? as u8);
        }
        for _ in 0..gaps[i] {
            bytes.extend([0x4e, 0x71]);
        }
    }
    bytes.extend([0x4e, 0x71]);
    Some((offsets, bytes))
}

#[test]
fn all_three_site_assignments_have_the_predicted_minimum_or_fail() {
    use BranchSize::{Auto, Byte, Word};
    // With gaps [0,62,0] and targets [c,exit,exit], only C is forced
    // initially. Widening C forces B, then widening B forces A.
    for gaps in [[0, 0, 0], [1, 30, 30], [0, 62, 2], [0, 62, 0], [63, 0, 0]] {
        for sizes in [[Auto; 3], [Byte, Auto, Word]] {
            for code in 0..64 {
                let targets = [code % 4, code / 4 % 4, code / 16];
                let case = (gaps, targets, sizes);
                let actual = source(gaps, targets, sizes).assemble(CodeLocation::new(ORIGIN));
                let least = (0..8)
                    .filter(|&mask| candidate(gaps, targets, sizes, mask).is_some())
                    .reduce(|left, right| left & right);
                let Some(mask) = least else {
                    assert!(
                        matches!(actual, Err(AssemblerError::ByteBranchOutOfRange { .. })),
                        "{case:?}: {actual:?}"
                    );
                    continue;
                };
                let (offsets, bytes) = candidate(gaps, targets, sizes, mask)
                    .unwrap_or_else(|| panic!("no pointwise minimum for {case:?}"));
                let actual = actual.unwrap_or_else(|e| panic!("{case:?}: {e}"));
                assert_eq!(actual.bytes(), bytes, "{case:?}");
                for (name, offset) in LABELS.into_iter().zip(offsets) {
                    let location = CodeLocation::new(ORIGIN + offset as u32);
                    assert_eq!(actual.label_location(name), Some(location), "{case:?}");
                }
            }
        }
    }
}

#[test]
fn widening_the_call_forces_the_preceding_branch_to_grow() {
    // Initial d(A) = +126, d(B) = +130. A longer B moves C beyond
    // A's byte range. Final C and exit are at offsets 132 and 138.
    let program = source([0, 62, 2], [2, 3, 2], [BranchSize::Auto; 3])
        .assemble(CodeLocation::new(ORIGIN))
        .unwrap();
    assert_eq!(&program.bytes()[..8], &[0x60, 0, 0, 130, 0x61, 0, 0, 132]);
    assert_eq!(&program.bytes()[132..134], &[0x66, 0xfe]);
    assert_eq!(
        program.label_location("c"),
        Some(CodeLocation::new(ORIGIN + 132))
    );
    assert_eq!(
        program.label_location("exit"),
        Some(CodeLocation::new(ORIGIN + 138))
    );
}
