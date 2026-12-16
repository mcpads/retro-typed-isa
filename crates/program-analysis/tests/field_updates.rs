//! Closed word updates with independent load and store obligations.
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
const LOAD: I = I::MovLR0LoadIndexed {
    rm: R::R4,
    rn: R::R3,
};
const STORE: I = I::MovLR0StoreIndexed {
    rm: R::R3,
    rn: R::R4,
};
const ADD: I = I::AddImm { rn: R::R3, imm: -7 };
const OFFSET: I = I::MovImm { rn: R::R0, imm: 12 };
const OPS: [I; 7] = [OFFSET, LOAD, ADD, I::Nop, STORE, I::Rts, I::Nop];
const READ: FieldRead<'_, L> = FieldRead {
    site: 2,
    base: reg(R::R4),
    offset: 12,
    destination: reg(R::R3),
    uses: &[4],
};
const UPDATE: FieldUpdate = FieldUpdate {
    load: 2,
    store: 8,
    delta: -7,
};

fn check(
    ops: &[I],
    reads: &[FieldRead<'_, L>],
    updates: &[FieldUpdate],
    allow: bool,
) -> Result<Proof, Error<sh4::SemanticError, L>> {
    let code = ops
        .iter()
        .enumerate()
        .map(|(i, &op)| (i as u32 * 2, op))
        .collect::<Vec<_>>();
    let f = Function::new(0, &code, Contract::default())
        .with_field_reads(reads)
        .with_field_updates(updates);
    verify_sh4_with_literals(&[f], MODE, 4, &[], |_| allow)
}

#[test]
fn sum_of_nontrapping_adds_is_checked_without_assuming_a_memory_value() {
    let mut ops = OPS;
    check(&ops, &[READ], &[UPDATE], true).unwrap();
    ops[2] = I::AddImm {
        rn: R::R3,
        imm: -11,
    };
    ops[3] = I::AddImm { rn: R::R3, imm: 4 };
    check(&ops, &[READ], &[UPDATE], true).unwrap();
    assert!(matches!(
        check(&ops, &[READ], &[UPDATE], false),
        Err(Error::Path {
            source: PathError::Rejected(_, ReadyError::Policy(Violation::Store(_))),
            ..
        })
    ));
    ops[3] = I::AddImm { rn: R::R3, imm: -4 };
    // A perfectly valid consumer of the field, but the wrong value is stored.
    check(&ops, &[READ], &[], true).unwrap();
    assert!(matches!(
        check(&ops, &[READ], &[UPDATE], true),
        Err(Error::Path {
            source: PathError::Rejected(_, ReadyError::Policy(Violation::FieldDelta(8, -7, -15))),
            ..
        })
    ));
}

#[test]
fn a_valid_load_does_not_authorize_a_different_operand_access_or_store() {
    for op in [
        I::Nop,
        I::MovWR0StoreIndexed {
            rm: R::R3,
            rn: R::R4,
        },
        I::MovLR0StoreIndexed {
            rm: R::R5,
            rn: R::R4,
        },
        I::MovLR0StoreIndexed {
            rm: R::R3,
            rn: R::R5,
        },
        I::MovLStore {
            rm: R::R3,
            rn: R::R4,
        },
        LOAD,
    ] {
        let mut ops = OPS;
        ops[4] = op;
        assert!(
            matches!(
                check(&ops, &[READ], &[UPDATE], true),
                Err(Error::Path {
                    source: PathError::Rejected(
                        _,
                        ReadyError::Policy(Violation::FieldUpdate(8, _))
                    ),
                    ..
                })
            ),
            "{op:?}"
        );
    }
    for op in [
        STORE,
        LOAD,
        I::Shll { rn: R::R3 },
        I::AddImm { rn: R::R5, imm: 0 },
        I::Bt { disp: 0 },
    ] {
        let mut ops = OPS;
        ops[3] = op;
        assert!(
            matches!(
                check(&ops, &[READ], &[UPDATE], true),
                Err(Error::Path {
                    source: PathError::Rejected(
                        _,
                        ReadyError::Policy(Violation::FieldUpdate(6, _))
                    ),
                    ..
                })
            ),
            "{op:?}"
        );
    }
}

#[test]
fn register_tests_can_observe_the_value_but_must_preserve_it() {
    let mut ops = OPS;
    for op in [
        I::CmpPl { rn: R::R3 },
        I::CmpGe {
            rm: R::R2,
            rn: R::R3,
        },
    ] {
        ops[3] = op;
        check(&ops, &[READ], &[UPDATE], true).unwrap();
    }
    for op in [I::CmpPl { rn: R::R4 }, I::Shll { rn: R::R3 }] {
        ops[3] = op;
        assert!(check(&ops, &[READ], &[UPDATE], true).is_err());
    }
}

#[test]
fn an_edge_into_the_middle_and_a_load_in_a_slot_are_rejected() {
    // The branch can skip both the load and its declared use.
    let ops = [
        OFFSET,
        I::Bt { disp: 1 },
        LOAD,
        ADD,
        I::Nop,
        STORE,
        I::Rts,
        I::Nop,
    ];
    let reads = [FieldRead {
        site: 4,
        uses: &[6],
        ..READ
    }];
    let updates = [FieldUpdate {
        load: 4,
        store: 10,
        ..UPDATE
    }];
    check(&ops, &reads, &[], true).unwrap();
    assert!(check(&ops, &reads, &updates, true).is_err());
    let mut ops = ops;
    ops[1] = I::Bra { disp: 0 };
    check(&ops, &reads, &[], true).unwrap();
    assert!(matches!(
        check(&ops, &reads, &updates, true),
        Err(Error::Path {
            source: PathError::Rejected(_, ReadyError::Policy(Violation::FieldUpdate(4, _))),
            ..
        })
    ));
}

#[test]
fn contracts_identify_unique_nonoverlapping_local_intervals() {
    assert!(matches!(
        check(&OPS, &[], &[UPDATE], true),
        Err(Error::Contract(0))
    ));
    assert!(matches!(
        check(&OPS, &[READ], &[UPDATE, UPDATE], true),
        Err(Error::Contract(0))
    ));
    for store in [0, 2, 5, 14] {
        assert!(matches!(
            check(&OPS, &[READ], &[FieldUpdate { store, ..UPDATE }], true),
            Err(Error::Contract(0))
        ));
    }
    let ext = Function::external(0, Contract::default()).with_field_updates(&[UPDATE]);
    let body = Function::new(8, &[(8, I::Rts), (10, I::Nop)], Contract::default());
    assert!(matches!(
        verify_sh4_with_literals(&[ext, body], MODE, 4, &[], |_| false),
        Err(Error::Contract(0))
    ));
}

#[test]
fn sh2_can_store_through_an_equivalent_address_expression() {
    use sh2::{Instruction::*, Location::Register as Gpr, Register as S};
    let code = [
        (0, MovImm { rn: S::R0, imm: 16 }),
        (
            2,
            MovLDispLoad {
                disp: 4,
                rm: S::R5,
                rn: S::R6,
            },
        ),
        (4, AddImm { rn: S::R6, imm: 1 }),
        (
            6,
            MovLR0StoreIndexed {
                rm: S::R6,
                rn: S::R5,
            },
        ),
        (8, Rts),
        (10, Nop),
    ];
    let reads = [FieldRead {
        site: 2,
        offset: 16,
        base: Gpr(S::R5),
        destination: Gpr(S::R6),
        uses: &[4],
    }];
    let updates = [FieldUpdate {
        load: 2,
        store: 6,
        delta: 1,
    }];
    let run = |code: &[_]| {
        let f = Function::new(0, code, Contract::default())
            .with_field_reads(&reads)
            .with_field_updates(&updates);
        verify_sh2(&[f], 4, |_| true)
    };
    run(&code).unwrap();
    let mut wrong = code;
    wrong[0].1 = MovImm { rn: S::R0, imm: 12 };
    assert!(run(&wrong).is_err());
}

#[test]
fn psx_respects_the_load_delay_and_both_register_operands() {
    use psx_r3000a::{Instruction as P, Location::Gpr, Register as S};
    let run = |early, rs, base| {
        let add = P::Addiu {
            rt: S::V0,
            rs,
            immediate: -8,
        };
        let code = [
            (
                0,
                P::Lw {
                    rt: S::V0,
                    base: S::A0,
                    offset: 8,
                },
            ),
            (4, if early { add.clone() } else { P::nop() }),
            (8, if early { P::nop() } else { add }),
            (
                12,
                P::Sw {
                    rt: S::V0,
                    base,
                    offset: 8,
                },
            ),
            (16, P::Jr { rs: S::RA }),
            (20, P::nop()),
        ];
        let uses = [if early { 4 } else { 8 }];
        let reads = [FieldRead {
            site: 0,
            offset: 8,
            base: Gpr(S::A0),
            destination: Gpr(S::V0),
            uses: &uses,
        }];
        let updates = [FieldUpdate {
            load: 0,
            store: 12,
            delta: -8,
        }];
        let f = Function::new(0, &code, Contract::default())
            .with_field_reads(&reads)
            .with_field_updates(&updates);
        verify_psx(&[f], 8, |_| true)
    };
    run(false, S::V0, S::A0).unwrap();
    assert!(run(false, S::V1, S::A0).is_err());
    assert!(run(false, S::V0, S::A1).is_err());
    assert!(matches!(
        run(true, S::V0, S::A0),
        Err(Error::Path {
            source: PathError::Rejected(1, ReadyError::PendingAccess(Gpr(S::V0))),
            ..
        })
    ));
}
