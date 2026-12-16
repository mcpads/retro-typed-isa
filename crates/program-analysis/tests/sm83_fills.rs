use program_analysis::{
    ByteSpan,
    calls::sm83::{Call, Contract, GuardError, Proof, verify},
};
use sm83::{
    AluOperation::{Sub, Xor},
    ByteOperand::{A, B, C},
    Condition::{Nz, Z},
    IndirectAddress,
    Instruction::{self, *},
    Register16::{De, Hl},
};

const STORE: Instruction = LoadIndirectFromA(IndirectAddress::HlIncrement);
const OPS: [(u16, Instruction); 10] = [
    (0x100, Load16Immediate(Hl, 0xc100)),
    (0x103, Alu8(Xor, A)),
    (0x104, Load8Immediate(B, 8)),
    (0x106, Nop),
    (0x107, STORE),
    (0x108, Decrement8(B)),
    (0x109, Nop),
    (0x10a, JumpRelativeIf(Nz, -5)),
    (0x10c, Nop),
    (0x10d, Return),
];

fn span(base: u32, len: u32) -> ByteSpan {
    ByteSpan::new(base, len).unwrap()
}

fn frame(code: &[(u16, Instruction)], calls: &[Call]) -> Proof {
    verify(
        code,
        code[0].0,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            calls,
            ..Default::default()
        },
        |_, _| true,
    )
    .unwrap()
}

fn check(proof: &Proof) -> Result<(), GuardError> {
    proof.verify_byte_fill(0x100..0x10c, 0x107, span(0xc100, 8), 0)
}

#[test]
fn fills_allow_independent_setup_decrement_and_branch_encodings() {
    check(&frame(&OPS, &[])).unwrap();
    let mut ops = OPS;
    ops[1].1 = Alu8(Sub, A);
    check(&frame(&ops, &[])).unwrap();
    for count in [1, 2, 127, 128, 255] {
        let code = [
            (0x100, Load8Immediate(B, count)),
            (0x102, Load8Immediate(A, 0xa5)),
            (0x104, Load16Immediate(Hl, 0xc100)),
            (0x107, Decrement8(B)),
            (0x108, STORE),
            (0x109, JumpIf(Nz, 0x107)),
            (0x10c, Return),
        ];
        let proof = frame(&code, &[]);
        let destination = span(0xc100, u32::from(count));
        proof
            .verify_byte_fill(0x100..0x10c, 0x107, destination, 0xa5)
            .unwrap();
        assert!(
            proof
                .verify_byte_fill(0x100..0x10c, 0x107, destination, 0)
                .is_err()
        );
    }
}

#[test]
fn the_error_points_to_the_load_that_changed_the_extent() {
    for (index, wrong) in [
        (0, Load16Immediate(Hl, 0xc101)),
        (2, Load8Immediate(B, 0)),
        (2, Load8Immediate(B, 9)),
    ] {
        let mut ops = OPS;
        ops[index].1 = wrong;
        let err = check(&frame(&ops, &[])).unwrap_err();
        assert!(matches!(err, GuardError::Invalid(pc, _) if pc == ops[index].0));
    }
}

#[test]
fn stores_must_preserve_a_advance_once_and_test_the_unique_decrement() {
    for (index, op) in [
        (0, Load16Immediate(De, 0xc100)),
        (1, Nop),
        (1, Alu8(Xor, B)),
        (2, Load8Immediate(C, 8)),
        (3, STORE),
        (4, Nop),
        (4, LoadIndirectFromA(IndirectAddress::HlDecrement)),
        (4, LoadIndirectFromA(IndirectAddress::De)),
        (5, Nop),
        (5, Decrement8(C)),
        (6, STORE),
        (6, Increment16(Hl)),
        (6, Decrement8(B)),
        (6, Load8(A, C)),
        (6, Alu8(Xor, A)),
        (7, JumpRelativeIf(Z, -5)),
        (7, JumpRelativeIf(Nz, -4)),
        (7, JumpRelativeIf(Nz, -6)),
    ] {
        let mut ops = OPS;
        ops[index].1 = op;
        assert!(check(&frame(&ops, &[])).is_err(), "{index} {op:?}");
    }
}

#[test]
fn the_declared_prefix_and_destination_are_exact_and_nonwrapping() {
    let proof = frame(&OPS, &[]);
    let dst = span(0xc100, 8);
    for end in [0x100, 0x104, 0x10a, 0x10b, 0x10d] {
        assert!(proof.verify_byte_fill(0x100..end, 0x107, dst, 0).is_err());
    }
    for head in [0xff, 0x100, 0x101, 0x106, 0x108, 0x10c] {
        assert!(proof.verify_byte_fill(0x100..0x10c, head, dst, 0).is_err());
    }
    for n in [7, 9, 256, 264] {
        assert!(
            proof
                .verify_byte_fill(0x100..0x10c, 0x107, span(0xc100, n), 0)
                .is_err()
        );
    }
    for base in [0xfa, 0x101, 0x10d, 0xfff7, 0xfff8, 0xfffd] {
        let mut ops = OPS;
        ops[0].1 = Load16Immediate(Hl, base);
        let result =
            frame(&ops, &[]).verify_byte_fill(0x100..0x10c, 0x107, span(u32::from(base), 8), 0);
        assert_eq!(result.is_ok(), base == 0xfff7, "{base:#x}");
    }
}

#[test]
fn the_setup_cannot_be_skipped_or_reentered() {
    let mut bypass = vec![(0xfd, JumpIf(Z, 0x10c))];
    bypass.extend(OPS);
    assert!(check(&frame(&bypass, &[])).is_err());
    for target in [0x100, 0x104, 0x107, 0x108] {
        let mut ops = OPS[..8].to_vec();
        ops.extend([(0x10c, JumpIf(Z, target)), (0x10f, Return)]);
        assert!(matches!(
            check(&frame(&ops, &[])),
            Err(GuardError::Invalid(0x10c, _))
        ));
    }
    // A jump to just before the setup can re-enter via a fallthrough
    // or a resumed external call without a branch to the entry.
    let call = Call {
        site: 0xfd,
        target: 0x900,
        stack_results: 0,
    };
    for (pc, predecessor, calls) in [
        (0xff, Nop, &[][..]),
        (
            call.site,
            Instruction::Call(call.target),
            std::slice::from_ref(&call),
        ),
    ] {
        let mut ops = OPS[..8].to_vec();
        ops.extend([(0x10c, JumpIf(Z, pc)), (0x10f, Return), (pc, predecessor)]);
        assert!(matches!(check(&frame(&ops, calls)), Err(GuardError::Invalid(at, _)) if at == pc));
    }
}
