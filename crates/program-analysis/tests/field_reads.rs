//! Entry-relative loads and their consumers, independent of any object contents.
use program_analysis::{ReadyError, calls::*};
use sh4::{
    FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterLocation as G, Instruction as I,
    Location as L, Register as R,
};
use typed_isa_core::PathError;

const MODE: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);
const fn reg(r: R) -> L {
    L::General(G::Primary(r))
}
const LOAD: I = I::MovLLoad {
    rm: R::R4,
    rn: R::R2,
};
const USE: I = I::Shll { rn: R::R2 };
const FIELD: FieldRead<'_, L> = FieldRead {
    site: 0,
    base: reg(R::R4),
    offset: 0,
    destination: reg(R::R2),
    uses: &[2],
};

fn check(ops: &[I], reads: &[FieldRead<'_, L>]) -> Result<Proof, Error<sh4::SemanticError, L>> {
    let code = ops
        .iter()
        .enumerate()
        .map(|(i, &op)| (i as u32 * 2, op))
        .collect::<Vec<_>>();
    let f = Function::new(0, &code, Contract::default()).with_field_reads(reads);
    verify_sh4_with_literals(&[f], MODE, 4, &[], |_| false)
}

fn violation(e: Error<sh4::SemanticError, L>) -> Violation<L> {
    let Error::Path {
        source: PathError::Rejected(_, ReadyError::Policy(v)),
        ..
    } = e
    else {
        panic!("{e}")
    };
    v
}

#[test]
fn indexed_load_uses_the_old_index_and_can_feed_several_consumers() {
    let field = FieldRead {
        site: 2,
        offset: 12,
        destination: reg(R::R0),
        uses: &[4, 6, 10],
        ..FIELD
    };
    let mut ops = [
        I::MovImm { imm: 12, rn: R::R0 },
        I::MovLR0LoadIndexed {
            rm: R::R4,
            rn: R::R0,
        },
        I::CmpEqImm { imm: 4 },
        I::CmpEqImm { imm: 9 },
        I::Rts,
        I::Shll2 { rn: R::R0 },
    ];
    check(&ops, &[field]).unwrap();
    for wrong in [I::MovImm { imm: 16, rn: R::R0 }, I::Nop] {
        ops[0] = wrong;
        assert!(matches!(
            violation(check(&ops, &[field]).unwrap_err()),
            Violation::Field(2, _, _, 12, _)
        ));
    }
}

#[test]
fn aliasing_the_destination_and_negative_offsets_use_the_pre_load_address() {
    let field = FieldRead {
        site: 2,
        offset: -4,
        destination: reg(R::R4),
        uses: &[4],
        ..FIELD
    };
    let mut ops = [
        I::AddImm { imm: -4, rn: R::R4 },
        I::MovLLoad {
            rm: R::R4,
            rn: R::R4,
        },
        I::Shll { rn: R::R4 },
        I::Rts,
        I::Nop,
    ];
    check(&ops, &[field]).unwrap();
    for wrong in [
        I::MovLLoad {
            rm: R::R5,
            rn: R::R4,
        },
        I::MovWLoad {
            rm: R::R4,
            rn: R::R4,
        },
        I::MovLLoad {
            rm: R::R4,
            rn: R::R2,
        },
        I::Nop,
    ] {
        ops[1] = wrong;
        assert!(matches!(
            violation(check(&ops, &[field]).unwrap_err()),
            Violation::Field(2, _, _, -4, _)
        ));
    }
}

#[test]
fn one_bypass_or_one_overwrite_invalidates_the_join_even_for_another_identical_load() {
    let field = FieldRead {
        uses: &[6],
        ..FIELD
    };
    let mut ops = [LOAD, I::Bt { disp: 0 }, I::Nop, USE, I::Rts, I::Nop];
    check(&ops, &[field]).unwrap();
    for wrong in [LOAD, USE, I::MovImm { imm: 0, rn: R::R2 }] {
        ops[2] = wrong;
        assert!(matches!(
            violation(check(&ops, &[field]).unwrap_err()),
            Violation::FieldUse(6, _, 0)
        ));
    }
    ops[2] = LOAD;
    assert!(matches!(
        violation(check(&ops, &[FieldRead { site: 4, ..field }]).unwrap_err()),
        Violation::FieldUse(6, _, 4)
    ));
    for op in [
        I::Nop,
        I::Shll { rn: R::R3 },
        I::MovImm { imm: 4, rn: R::R2 },
    ] {
        assert!(matches!(
            violation(check(&[LOAD, op, I::Rts, I::Nop], &[FIELD]).unwrap_err()),
            Violation::FieldUse(2, _, 0)
        ));
    }
    // A read-modify-write can be the last use only.
    let twice = FieldRead {
        uses: &[2, 4],
        ..FIELD
    };
    assert!(matches!(
        violation(check(&[LOAD, USE, USE, I::Rts, I::Nop], &[twice]).unwrap_err()),
        Violation::FieldUse(4, _, 0)
    ));
}

#[test]
fn returning_call_ends_the_load_even_with_a_preserved_register() {
    let code = [
        (0, LOAD),
        (2, I::StsLPr { rn: R::R15 }),
        (4, I::Bsr { disp: 12 }),
        (6, I::Nop),
        (8, USE),
        (10, I::LdsLPr { rm: R::R15 }),
        (12, I::Rts),
        (14, I::Nop),
    ];
    let reads = [FieldRead {
        uses: &[8],
        ..FIELD
    }];
    let saved = [reg(R::R2)];
    let functions = [
        Function::new(0, &code, Contract::default()).with_field_reads(&reads),
        Function::external(
            32,
            Contract {
                preserves: &saved,
                ..Default::default()
            },
        ),
    ];
    let e = verify_sh4_with_literals(&functions, MODE, 4, &[], |_| false).unwrap_err();
    assert!(matches!(violation(e), Violation::FieldUse(8, _, 0)));
}

#[test]
fn declarations_are_local_nonempty_and_unique_and_cannot_track_the_stack() {
    let code = [LOAD, USE, I::Rts, I::Nop];
    for invalid in [
        FieldRead { site: 8, ..FIELD },
        FieldRead { offset: 2, ..FIELD },
        FieldRead {
            base: reg(R::R15),
            ..FIELD
        },
        FieldRead {
            base: L::Pr,
            ..FIELD
        },
        FieldRead {
            destination: reg(R::R15),
            ..FIELD
        },
        FieldRead { uses: &[], ..FIELD },
        FieldRead {
            uses: &[2, 2],
            ..FIELD
        },
        FieldRead {
            uses: &[0],
            ..FIELD
        },
        FieldRead {
            uses: &[8],
            ..FIELD
        },
    ] {
        assert!(matches!(check(&code, &[invalid]), Err(Error::Contract(0))));
    }
    assert!(matches!(
        check(&code, &[FIELD, FIELD]),
        Err(Error::Contract(0))
    ));
    let ext = Function::external(0, Contract::default()).with_field_reads(&[FIELD]);
    let body = Function::new(8, &[(8, I::Rts), (10, I::Nop)], Contract::default());
    assert!(matches!(
        verify_sh4_with_literals(&[ext, body], MODE, 4, &[], |_| false),
        Err(Error::Contract(0))
    ));
}

#[test]
fn sh2_displacement_counts_bytes_and_the_return_slot_can_consume_the_load() {
    use sh2::{Instruction::*, Location::Register as Gpr, Register as S};
    let code = [
        (
            0,
            MovLDispLoad {
                disp: 4,
                rm: S::R5,
                rn: S::R6,
            },
        ),
        (2, Rts),
        (4, Shll { rn: S::R6 }),
    ];
    let check = |offset| {
        let reads = [FieldRead {
            site: 0,
            offset,
            base: Gpr(S::R5),
            destination: Gpr(S::R6),
            uses: &[4],
        }];
        let f = Function::new(0, &code, Contract::default()).with_field_reads(&reads);
        verify_sh2(&[f], 4, |_| false)
    };
    check(16).unwrap();
    assert!(check(4).is_err());
}

#[test]
fn psx_requires_the_delayed_load_to_be_ready_before_consumption() {
    use psx_r3000a::{Instruction as P, Location::Gpr, Register as PReg};
    let load = P::Lw {
        rt: PReg::V0,
        base: PReg::A0,
        offset: 8,
    };
    let use_it = P::Addiu {
        rt: PReg::V1,
        rs: PReg::V0,
        immediate: 1,
    };
    let run = |early, offset| {
        let code = [
            (0, load.clone()),
            (4, if early { use_it.clone() } else { P::nop() }),
            (8, use_it.clone()),
            (12, P::Jr { rs: PReg::RA }),
            (16, P::nop()),
        ];
        let uses = [if early { 4 } else { 8 }];
        let reads = [FieldRead {
            site: 0,
            offset,
            base: Gpr(PReg::A0),
            destination: Gpr(PReg::V0),
            uses: &uses,
        }];
        verify_psx(
            &[Function::new(0, &code, Contract::default()).with_field_reads(&reads)],
            8,
            |_| false,
        )
    };
    run(false, 8).unwrap();
    assert!(run(false, 12).is_err());
    assert!(matches!(
        run(true, 8),
        Err(Error::Path {
            source: PathError::Rejected(1, ReadyError::PendingAccess(Gpr(PReg::V0))),
            ..
        })
    ));
}
