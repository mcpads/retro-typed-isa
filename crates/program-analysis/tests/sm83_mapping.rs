use program_analysis::{
    ByteSpan,
    calls::sm83::{Contract, CopyLoop, GuardError, Proof, verify},
    routines::sm83::Scan,
};
use sm83::{
    AluOperation::{Add, Cp, Or, Xor},
    ByteOperand::{A, B, C, D, E, IndirectHl},
    ByteRegister as R,
    Condition::{self, Nz, Z},
    IndirectAddress, Instruction as I,
    Instruction::*,
    Register16::{De, Hl},
};

fn span(start: u32, count: u32) -> ByteSpan {
    ByteSpan::new(start, count).unwrap()
}

fn proof(ops: &[(u16, I)]) -> Proof {
    verify(
        ops,
        ops[0].0,
        &Contract {
            stack_bytes: 2,
            return_offset: Some(0),
            ..Default::default()
        },
        |_, _| true,
    )
    .unwrap()
}

const MAP: [(u16, I); 13] = [
    (0, Load16Immediate(Hl, 0x4100)),
    (3, Load16Immediate(De, 0xc000)),
    (6, Load8Immediate(B, 3)),
    (8, LoadAFromIndirect(IndirectAddress::HlIncrement)),
    (9, AluImmediate(Cp, 0x80)),
    (11, Load8Immediate(A, 9)), // preserves CP flags
    (13, JumpRelativeIf(Condition::C, 2)),
    (15, Load8Immediate(A, 7)),
    (17, LoadIndirectFromA(IndirectAddress::De)),
    (18, Increment16(De)),
    (19, Decrement8(B)),
    (20, JumpRelativeIf(Nz, -14)),
    (22, Return),
];

fn copy() -> CopyLoop {
    CopyLoop {
        head: 8,
        destination: span(0xc000, 3),
    }
}

fn format(b: u8) -> u8 {
    if b < 128 { 9 } else { 7 }
}

#[test]
fn each_counterexample_identifies_one_input_and_the_stored_value() {
    let p = proof(&MAP);
    let check = |wrong| {
        p.verify_mapped_copy(0..22, span(0x4100, 3), copy(), |b| {
            if Some(b) == wrong { 0 } else { format(b) }
        })
    };
    check(None).unwrap();
    for b in 0..=255 {
        assert_eq!(
            check(Some(b)),
            Err(GuardError::MappedByte(17, b, 0, format(b)))
        );
    }
    // The ordinary copy claim still requires unmodified input.
    assert!(
        p.verify_byte_copies(0..22, span(0x4100, 3), &[copy()])
            .is_err()
    );
}

#[test]
fn map_must_keep_its_cursors_latch_and_common_store() {
    for (i, wrong) in [
        (0, Load16Immediate(Hl, 0x4101)),
        (1, Load16Immediate(De, 0x4100)),
        (2, Load8Immediate(B, 2)),
        (3, LoadAFromIndirect(IndirectAddress::De)),
        (4, Load8Immediate(A, 7)),             // no comparison
        (6, JumpRelativeIf(Condition::C, -7)), // back to read
        (6, JumpRelativeIf(Condition::C, 3)),  // skip store
        (8, Nop),
        (9, Increment16(Hl)),
        (10, Decrement8(C)),
        (11, JumpRelativeIf(Nz, -13)),
    ] {
        let mut code = MAP;
        code[i].1 = wrong;
        let error = proof(&code).verify_mapped_copy(0..22, span(0x4100, 3), copy(), format);
        assert!(
            matches!(error, Err(GuardError::Invalid(..))),
            "{wrong:?}: {error:?}"
        );
    }
    let mut code = MAP.to_vec();
    code.splice(5..6, [(11, Alu8(Xor, A)), (12, Nop)]);
    assert!(matches!(
        proof(&code).verify_mapped_copy(0..22, span(0x4100, 3), copy(), format),
        Err(GuardError::Invalid(13, _))
    ));
    // Even a never-taken edge may not bypass the store.
    code = MAP.to_vec();
    code[4].1 = AluImmediate(Cp, 0);
    code[6].1 = JumpRelativeIf(Condition::C, 3);
    assert!(matches!(
        proof(&code).verify_mapped_copy(0..22, span(0x4100, 3), copy(), |_| 7),
        Err(GuardError::Invalid(17, _))
    ));
}

const PREFIX: [(u16, I); 22] = [
    (0, Load16Immediate(Hl, 0x4000)),
    (3, Load8Immediate(B, 3)),
    (5, Load8Immediate(C, 0)),
    (7, Load8(A, C)),
    (8, AluImmediate(Add, 0xfd)),
    (10, Alu8(Cp, IndirectHl)),
    (11, JumpRelativeIf(Nz, 7)), // first mismatch at 20
    (13, Increment8(C)),
    (14, Increment16(Hl)),
    (15, Decrement8(B)),
    (16, JumpRelativeIf(Nz, -11)),
    (18, JumpRelative(8)), // full at 28
    (20, LoadAFromIndirect(IndirectAddress::HlIncrement)),
    (21, AluImmediate(Cp, 0)),
    (23, JumpRelativeIf(Nz, 8)), // reject at 33
    (25, Decrement8(B)),
    (26, JumpRelativeIf(Nz, -8)),
    (28, Load8(A, C)),
    (29, Alu8(Or, A)),
    (30, JumpRelativeIf(Z, 1)),
    (32, Return),
    (33, Return),
];

#[test]
fn the_declared_prefix_result_must_reach_the_length_test() {
    let mut ops = PREFIX;
    ops[1].1 = Load8Immediate(E, 0);
    ops[2].1 = Load8Immediate(D, 3);
    ops[3].1 = Load8(A, E);
    ops[7].1 = Increment16(Hl);
    ops[8].1 = Increment8(E);
    ops[9].1 = Decrement8(D);
    ops[15].1 = Decrement8(D);
    ops[17].1 = Load8(A, E);
    let scan = Scan {
        source: span(0x4000, 3),
        remaining: R::D,
        length: R::E,
        reject: 33,
    };
    let p = proof(&ops);
    scan.verify_prefix(&p, 0..32, 0xfd, 0).unwrap();
    // A caller expecting the length in C cannot use this result.
    assert!(
        p.verify_padded_prefix(0..32, scan.source, 0xfd, 0, 33)
            .is_err()
    );
    ops[17].1 = Load8(A, C);
    assert!(scan.verify_prefix(&proof(&ops), 0..32, 0xfd, 0).is_err());

    // Even a consistently renamed scan cannot use the same live byte
    // for both the accepted length and the remaining count.
    ops[1].1 = Load8Immediate(D, 0);
    ops[3].1 = Load8(A, D);
    ops[8].1 = Increment8(D);
    ops[17].1 = Load8(A, D);
    let aliased = Scan {
        length: R::D,
        ..scan
    };
    assert!(aliased.verify_prefix(&proof(&ops), 0..32, 0xfd, 0).is_err());
}

#[test]
fn prefix_depends_on_the_counter_flags_and_not_the_order_of_independent_loads() {
    // The two setup bytes are independent. INC HL leaves Z unchanged.
    let mut ops = PREFIX;
    ops[1].1 = Load8Immediate(C, 0);
    ops[2].1 = Load8Immediate(B, 3);
    ops[8].1 = Decrement8(B);
    ops[9].1 = Increment16(Hl);
    let check =
        |ops: &[(u16, I)]| proof(ops).verify_padded_prefix(0..32, span(0x4000, 3), 0xfd, 0, 33);
    check(&ops).unwrap();

    // After the third match B is zero and C is three. Testing INC C
    // instead of DEC B would request a fourth byte.
    ops[7].1 = Decrement8(B);
    ops[8].1 = Increment8(C);
    assert!(matches!(check(&ops), Err(GuardError::Invalid(..))));
}

#[test]
fn prefix_bounds_disallow_overflow_and_ambiguous_padding() {
    let p = proof(&PREFIX);
    let source = span(0x4000, 3);
    p.verify_padded_prefix(0..32, source, 0xfd, 0, 33).unwrap();
    let all = ByteSpan::indexed(0, 0..=u32::MAX, 1, 1).unwrap();
    for (range, buf, first, pad, reject) in [
        (0..32, source, 0xfe, 0, 33), // last tag would wrap
        (0..32, source, 0xfd, 0xff, 33),
        (0..32, span(0xfffd, 3), 0xfd, 0, 33),
        (0..32, all, 0xfd, 0, 33),
        (0..32, span(0x4000, 256), 0, 0, 33),
        (0..32, source, 0xfd, 0, 32),
        (0..32, source, 0xfd, 0, 28),
        (0..30, source, 0xfd, 0, 33),
        (0..33, source, 0xfd, 0, 33),
        (0..32, span(0x4001, 3), 0xfd, 0, 33),
    ] {
        assert!(
            p.verify_padded_prefix(range, buf, first, pad, reject)
                .is_err()
        );
    }
}

#[test]
fn scan_cannot_skip_gaps_change_the_length_or_reverse_a_branch() {
    for (pc, bad) in [
        (3, Load8Immediate(B, 2)),
        (5, Load8Immediate(C, 1)),
        (10, Alu8(Cp, A)),
        (11, JumpRelativeIf(Nz, 8)), // skip the first padding read
        (13, Increment8(B)),
        (14, Nop),
        (16, JumpRelativeIf(Z, -11)),
        (18, JumpRelative(12)), // bypass the length check
        (20, LoadAFromIndirect(IndirectAddress::HlDecrement)),
        (21, AluImmediate(Cp, 1)),
        (23, JumpRelativeIf(Z, 8)),
        (25, Decrement8(C)),
        (26, JumpRelativeIf(Nz, -7)), // skip next read
        (29, Alu8(Xor, A)),
        (30, JumpRelativeIf(Nz, 1)),
    ] {
        let mut ops = PREFIX;
        ops.iter_mut().find(|(site, _)| *site == pc).unwrap().1 = bad;
        let result = proof(&ops).verify_padded_prefix(0..32, span(0x4000, 3), 0xfd, 0, 33);
        assert!(
            matches!(result, Err(GuardError::Invalid(..))),
            "{pc}: {bad:?}"
        );
    }
}

#[test]
fn absolute_reject_edges_work_but_an_outside_branch_cannot_skip_setup() {
    let mut scan = PREFIX;
    scan[14].1 = JumpRelativeIf(Nz, 9);
    scan[19].1 = JumpIf(Z, 34);
    scan[20].0 = 33;
    scan[21].0 = 34;
    proof(&scan)
        .verify_padded_prefix(0..33, span(0x4000, 3), 0xfd, 0, 34)
        .unwrap();

    let mut ops = vec![(0x100, JumpIf(Z, 20)), (0x103, Jump(0))];
    ops.extend(scan);
    assert!(matches!(
        proof(&ops).verify_padded_prefix(0..33, span(0x4000, 3), 0xfd, 0, 34),
        Err(GuardError::Invalid(0x100, _))
    ));
}
