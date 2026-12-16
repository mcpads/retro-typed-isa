use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, CopyLoop, GuardError, Proof, verify},
};
use sm83::{
    ByteOperand::{A, B, C},
    Condition::{Nz, Z},
    IndirectAddress,
    Instruction::{self, *},
    Register16::{De, Hl},
};

const READ: Instruction = LoadAFromIndirect(IndirectAddress::HlIncrement);
const STORE: Instruction = LoadIndirectFromA(IndirectAddress::De);
const OPS: [(u16, Instruction); 18] = [
    (0, Load16Immediate(Hl, 0x5000)),
    (3, Load16Immediate(De, 0xc100)),
    (6, Load8Immediate(B, 3)),
    (8, READ),
    (9, STORE),
    (10, Increment16(De)),
    (11, Decrement8(B)),
    (12, JumpRelativeIf(Nz, -6)),
    (14, Load8Immediate(B, 5)),
    (16, Load16Immediate(De, 0xc200)),
    (19, Decrement8(B)),
    (20, READ),
    (21, Nop),
    (22, STORE),
    (23, Increment16(De)),
    (24, JumpIf(Nz, 19)),
    (27, Nop),
    (28, Return),
];

fn span(start: u32, len: u32) -> ByteSpan {
    ByteSpan::new(start, len).unwrap()
}
fn copies() -> [CopyLoop; 2] {
    [
        CopyLoop {
            head: 8,
            destination: span(0xc100, 3),
        },
        CopyLoop {
            head: 19,
            destination: span(0xc200, 5),
        },
    ]
}

fn frame(code: &[(u16, Instruction)]) -> Proof {
    verify(
        code,
        code[0].0,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            ..Default::default()
        },
        |_, _| true,
    )
    .unwrap()
}
fn check(code: &[(u16, Instruction)]) -> Result<(), GuardError> {
    frame(code).verify_byte_copies(0..27, span(0x5000, 8), &copies())
}

#[test]
fn consecutive_loops_carry_hl_and_allow_independent_decrements() {
    check(&OPS).unwrap();
    let mut ops = OPS;
    for count in [1, 2, 127, 128, 255] {
        ops[2].1 = Load8Immediate(B, count);
        let mut loops = copies();
        loops[0].destination = span(0xc100, u32::from(count));
        frame(&ops)
            .verify_byte_copies(0..27, span(0x5000, 5 + u32::from(count)), &loops)
            .unwrap();
    }
}

#[test]
fn changing_a_count_pointer_stride_data_dependency_or_latch_breaks_the_proof() {
    for (idx, op) in [
        (0, Load16Immediate(Hl, 0x5001)),
        (1, Load16Immediate(De, 0xc101)),
        (2, Load8Immediate(B, 0)),
        (2, Load8Immediate(B, 4)),
        (3, LoadAFromIndirect(IndirectAddress::HlDecrement)),
        (4, Nop),
        (5, Decrement16(De)),
        (6, Decrement8(C)),
        (7, JumpRelativeIf(Z, -6)),
        (7, JumpRelativeIf(Nz, -5)),
        (8, Load8Immediate(B, 4)),
        (9, Load16Immediate(Hl, 0x5000)),
        (10, Nop),
        (12, Load8(A, C)),
        (12, Decrement8(B)),
        (12, STORE),
        (12, READ),
        (12, Increment16(De)),
        (15, JumpIf(Nz, 8)),
    ] {
        let mut ops = OPS;
        ops[idx].1 = op;
        assert!(check(&ops).is_err(), "{op:?}");
    }
    let mut ops = OPS;
    ops.swap(3, 4);
    (ops[3].0, ops[4].0) = (8, 9);
    assert!(check(&ops).is_err());
}

#[test]
fn an_interior_entry_can_bypass_a_setup_or_part_of_an_iteration() {
    let mut ops = vec![(40, JumpIf(Z, 22)), (43, Jump(0))];
    ops.extend(OPS);
    assert!(matches!(check(&ops), Err(GuardError::Invalid(40, _))));
    ops[0].1 = JumpIf(Z, 14);
    assert!(matches!(check(&ops), Err(GuardError::Invalid(40, _))));
    ops[0].1 = JumpIf(Z, 0);
    check(&ops).unwrap();
}

#[test]
fn declarations_cover_each_byte_and_each_loop_exactly() {
    let p = frame(&OPS);
    let loops = copies();
    for source in [span(0x5000, 7), span(0x5000, 9), span(0x4fff, 8)] {
        assert!(p.verify_byte_copies(0..27, source, &loops).is_err());
    }
    for head in [6, 12, 14, 17, 18, 20, 27, 28] {
        let mut changed = loops;
        changed[1].head = head;
        assert!(
            p.verify_byte_copies(0..27, span(0x5000, 8), &changed)
                .is_err()
        );
    }
    for end in [0, 1, 12, 14, 25, 28] {
        assert!(
            p.verify_byte_copies(0..end, span(0x5000, 8), &loops)
                .is_err()
        );
    }
    assert!(
        p.verify_byte_copies(0..27, span(0x5000, 3), &loops[..1])
            .is_err()
    );
    assert!(p.verify_byte_copies(0..27, span(0x5000, 8), &[]).is_err());
}

#[test]
fn matching_immediates_cannot_authorize_overlap_or_a_wrapping_cursor() {
    let mut ops = OPS;
    for dst in [1, 27, 0x4ffe, 0x5007, 0xc0ff, 0xc102, 0xfffb, 0xfffe] {
        ops[9].1 = Load16Immediate(De, dst);
        let mut loops = copies();
        loops[1].destination = span(u32::from(dst), 5);
        assert!(
            frame(&ops)
                .verify_byte_copies(0..27, span(0x5000, 8), &loops)
                .is_err(),
            "{dst:#x}"
        );
    }
    let mut ops = OPS;
    ops[0].1 = Load16Immediate(Hl, 0xfff8);
    assert!(
        frame(&ops)
            .verify_byte_copies(0..27, span(0xfff8, 8), &copies())
            .is_err()
    );
    ops[0].1 = Load16Immediate(Hl, 0xfff7);
    frame(&ops)
        .verify_byte_copies(0..27, span(0xfff7, 8), &copies())
        .unwrap();
}
