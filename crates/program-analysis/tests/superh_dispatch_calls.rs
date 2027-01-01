//! SH-1/SH-2/SH-DSP Software Manual REJ09B0171-0500O §§6.1.25, 33–34, 58.
//! <https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual>
//! SH-4 Software Manual REJ09B0318-0600 p.125 (FPSCR), §§9.26, 37, 48, 56–57, 88.
//! <https://www.renesas.com/en/document/mas/sh-4-software-manual>
//! Placed words from the manuals. These inputs do not use an encoder.
use program_analysis::{
    ByteSpan,
    calls::{Contract, aliases::AliasError, storage::StackPlacement},
    dispatch::*,
    memory::{Policy, StorageError, StorageWindow},
};
use sh2::{Instruction as I, Location as L, Location::Register as Reg, Register as R};

const TABLE: u32 = 0x2000;
const A: u32 = 0x3000;
const B: u32 = 0x4000;
const ORDERS: [u32; 3] = [A, B, A];
const BE: [u8; 12] = [0, 0, 0x30, 0, 0, 0, 0x40, 0, 0, 0, 0x30, 0];
const LE: [u8; 12] = [0, 0x30, 0, 0, 0, 0x40, 0, 0, 0, 0x30, 0, 0];
const START: [u16; 4] = [0x4008, 0x023e, 0x422b, 0xe280];
const LEAF: [u16; 2] = [0x000b, 0x0009];

fn code(start: u32, words: &[u16]) -> Vec<(u32, I)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &w)| (start + 2 * i as u32, sh2::decode_word(w).unwrap()))
        .collect()
}

fn contract<'a, T>(readable: &'a [ByteSpan]) -> ArmContract<'a, T> {
    ArmContract {
        alignment: 4,
        stack_limit: 4,
        placement: StackPlacement {
            sp: 0x8000,
            allocation: ByteSpan::new(0x7ffc, 4).unwrap(),
            windows: &[StorageWindow {
                logical: ByteSpan::ALL,
                space: 0,
                offset: 0,
            }],
            protected: &[],
        },
        memory: Policy {
            readable,
            ..Default::default()
        },
        preserves: &[],
        returns: &[],
    }
}

fn table() -> SuperhTable<'static, R> {
    SuperhTable {
        base_register: R::R3,
        base: TABLE,
        bytes: &BE,
        destinations: &ORDERS,
    }
}

type Check = Result<SuperhCalls<L>, SuperhError<sh2::SemanticError, L>>;
fn check(prefix: &[(u32, I)], table: SuperhTable<'_, R>, policy: &ArmContract<L>) -> Check {
    let a = code(A, &LEAF);
    let b = code(B, &LEAF);
    verify_sh2_calls(
        prefix,
        table,
        &[
            Arm {
                entry: A,
                code: &a,
                contract: Contract::default(),
            },
            Arm {
                entry: B,
                code: &b,
                contract: Contract::default(),
            },
        ],
        policy,
    )
}

#[test]
fn jump_uses_old_pointer_but_the_slot_replaces_its_register_in_each_arm() {
    let readable = [ByteSpan::new(TABLE, 12).unwrap()];
    let prefix = code(0x1000, &START);
    let proof = check(&prefix, table(), &contract(&readable)).unwrap();
    assert_eq!(proof.jump(), 0x1004);
    assert_eq!(proof.arms().roots(), &[A, B]);
    assert!(proof.prefix().cases().eq(ORDERS));
    for (selector, destination, index) in [(0, A, 0), (1, B, 4), (2, A, 8)] {
        assert_eq!(proof.destination(selector), Some(destination));
        assert_eq!(proof.arm_input(selector, Reg(R::R0)), Some(index));
        assert_eq!(proof.arm_input(selector, Reg(R::R2)), Some(0xffff_ff80));
        assert_eq!(proof.arm_input(selector, Reg(R::R3)), Some(TABLE));
    }
    assert_eq!(proof.destination(3), None);
    assert_eq!(proof.arm_input(u32::MAX, Reg(R::R3)), None);
    assert_eq!(proof.arms().peak(), 0);
    for r in 0..16 {
        let register = Reg(R::new(r).unwrap());
        assert_eq!(proof.reads_input(register), matches!(r, 0 | 3));
        assert_eq!(proof.may_write(register), matches!(r, 0 | 2));
    }
}

#[test]
fn local_prefix_checks_each_read_and_only_propagates_a_supplied_sp() {
    // The JMP sees R11 before the slot replaces it with R15.
    let code = code(0x1002, &[0x4008, 0x0b5e, 0x4b2b, 0x6bf3]);
    let t = SuperhTable {
        base_register: R::R5,
        ..table()
    };
    let readable = [ByteSpan::new(TABLE, 12).unwrap()];
    let policy = Policy {
        readable: &readable,
        ..Default::default()
    };
    for sp in [None, Some(0), Some(0x8000)] {
        let prefix = verify_sh2_prefix(&code, t, sp, &policy).unwrap();
        assert_eq!(prefix.code(), ByteSpan::new(0x1002, 8).unwrap());
        assert_eq!(prefix.table(), readable[0]);
        assert_eq!(prefix.jump(), 0x1006);
        assert!(prefix.cases().eq([A, B, A]));
        assert_eq!(prefix.destination(2), Some(A));
        assert_eq!(prefix.destination(3), None);
        assert_eq!(prefix.arm_input(2, Reg(R::R11)), sp);
        assert_eq!(prefix.arm_input(2, Reg(R::R0)), Some(8));
        assert_eq!(prefix.arm_input(3, Reg(R::R0)), None);
        assert!(prefix.reads_input(Reg(R::R15)));
        assert!(!prefix.reads_input(Reg(R::R11)));
        assert!(prefix.may_write(Reg(R::R11)));
    }
    let short = [ByteSpan::new(TABLE, 11).unwrap()];
    assert!(matches!(
        verify_sh2_prefix(
            &code,
            t,
            None,
            &Policy {
                readable: &short,
                ..policy
            }
        ),
        Err(SuperhError::Read(2))
    ));
    let wrong = SuperhTable {
        destinations: &[A, B, B],
        ..t
    };
    assert!(matches!(
        verify_sh2_prefix(&code, wrong, None, &policy),
        Err(SuperhError::Destination {
            selector: 2,
            actual: A
        })
    ));
}

#[test]
fn register_roles_follow_the_supplied_prefix() {
    // SHLL2 R0, MOV.L @(R0,R5),R11, JMP @R11, MOV R11,R7
    let prefix = code(0x1002, &[0x4008, 0x0b5e, 0x4b2b, 0x67b3]);
    let t = SuperhTable {
        base_register: R::R5,
        ..table()
    };
    let proof = check(&prefix, t, &contract(&[ByteSpan::ALL])).unwrap();
    assert_eq!(proof.jump(), 0x1006);
    assert_eq!(proof.arm_input(1, Reg(R::R7)), Some(B));
    assert_eq!(proof.arm_input(2, Reg(R::R11)), Some(A));
    assert!(proof.reads_input(Reg(R::R5)));
    assert!(!proof.reads_input(Reg(R::R11)));
    assert!(proof.may_write(Reg(R::R7)));
    assert!(!proof.may_write(Reg(R::R5)));
}

#[test]
fn only_declared_operands_and_slots_can_supply_route_inputs() {
    let readable = [ByteSpan::ALL];
    let policy = contract(&readable);
    for (i, op) in [
        (0, 0x4108), // SHLL2 R1
        (1, 0x023d), // MOV.W
        (1, 0x024e), // R4 is not the declared base
        (2, 0x432b), // JMP @R3
        (2, 0x420b), // JSR @R2
        (3, 0x6f23), // MOV R2,SP
        (3, 0x7201), // ADD #1,R2
        (3, 0x2342), // MOV.L R4,@R3
    ] {
        let mut raw = START;
        raw[i] = op;
        assert!(
            matches!(check(&code(0x1000, &raw), table(), &policy),
            Err(SuperhError::Instruction(pc)) if pc == 0x1000 + 2 * i as u32),
            "{op:04x}"
        );
    }
    // Each JMP here uses the exact load destination. The role conflict
    // by itself must suffice to refuse these otherwise coherent operands.
    for (base_register, load, jump) in [
        (R::R3, 0x033e, 0x432b),  // base overwritten by the load
        (R::R3, 0x003e, 0x402b),  // R0 overwritten by the load
        (R::R3, 0x0f3e, 0x4f2b),  // load into SP
        (R::R0, 0x020e, 0x422b),  // base aliased to the selector
        (R::R15, 0x02fe, 0x422b), // SP as table base
    ] {
        let t = SuperhTable {
            base_register,
            ..table()
        };
        let ops = code(0x1000, &[0x4008, load, jump, 0x0009]);
        assert!(matches!(
            check(&ops, t, &policy),
            Err(SuperhError::Instruction(0x1002))
        ));
    }
    let run = |slot| {
        check(
            &code(0x1000, &[0x4008, 0x023e, 0x422b, slot]),
            table(),
            &policy,
        )
    };
    let copied = run(0x62f3).unwrap(); // MOV SP,R2
    assert_eq!(copied.arm_input(1, Reg(R::R2)), Some(0x8000));
    assert!(copied.reads_input(Reg(R::R15)));
    let unknown = run(0x6253).unwrap(); // MOV R5,R2
    assert!(unknown.reads_input(Reg(R::R5)));
    assert_eq!(unknown.destination(1), Some(B));
    assert_eq!(unknown.arm_input(1, Reg(R::R2)), None);
    let id = code(0x1000, &[0x4008, 0x023e, 0x422b, 0x6883]); // MOV R8,R8
    let same = check(&id, table(), &policy).unwrap();
    assert!(same.reads_input(Reg(R::R8)) && same.may_write(Reg(R::R8)));
    assert!(matches!(
        check(
            &id,
            table(),
            &ArmContract {
                preserves: &[Reg(R::R8)],
                ..policy
            }
        ),
        Err(SuperhError::Preserve(Reg(R::R8)))
    ));
}

#[test]
fn every_row_requires_a_whole_aligned_read_including_the_final_byte() {
    let prefix = code(0x1000, &START);
    let run = |table, allowed: &[ByteSpan]| check(&prefix, table, &contract(allowed));
    let span = |p, n| ByteSpan::new(p, n).unwrap();
    run(table(), &[span(TABLE, 4), span(TABLE + 4, 8)]).unwrap();
    assert!(matches!(
        run(table(), &[span(TABLE, 11), span(TABLE + 11, 1)]),
        Err(SuperhError::Read(2))
    ));
    let all = &[ByteSpan::ALL];
    run(
        SuperhTable {
            base: 0xffff_fff4,
            ..table()
        },
        all,
    )
    .unwrap();
    for base in [TABLE + 2, 0xffff_fff8, 0x1004, A] {
        assert!(matches!(
            run(SuperhTable { base, ..table() }, all),
            Err(SuperhError::Placement)
        ));
    }
    for proposal in [
        SuperhTable {
            bytes: &BE[..11],
            ..table()
        },
        SuperhTable {
            destinations: &[A, B],
            ..table()
        },
        SuperhTable {
            bytes: &[],
            destinations: &[],
            ..table()
        },
    ] {
        assert!(matches!(run(proposal, all), Err(SuperhError::Placement)));
    }
    assert!(matches!(
        run(
            SuperhTable {
                destinations: &[A, B, B],
                ..table()
            },
            all
        ),
        Err(SuperhError::Destination {
            selector: 2,
            actual: A
        })
    ));
    let mut hole = prefix.clone();
    hole[3].0 += 2;
    let mut wrap = prefix.clone();
    wrap.iter_mut()
        .zip([0xffff_fffa, 0xffff_fffc, 0xffff_fffe, 0])
        .for_each(|(p, pc)| p.0 = pc);
    for candidate in [&hole[..], &wrap, &prefix[..3]] {
        assert!(matches!(
            check(candidate, table(), &contract(all)),
            Err(SuperhError::Placement)
        ));
    }
}

#[test]
fn two_rows_for_one_destination_must_each_satisfy_its_requirements() {
    let prefix = code(0x1000, &START);
    let a = code(A, &LEAF);
    let b = code(B, &LEAF);
    let test = |upper| {
        verify_sh2_calls(
            &prefix,
            table(),
            &[
                Arm {
                    entry: B,
                    code: &b,
                    contract: Contract::default(),
                },
                Arm {
                    entry: A,
                    code: &a,
                    contract: Contract {
                        requires: &[
                            (Reg(R::R0), 0..=upper),
                            (Reg(R::R2), 0xffff_ff80..=0xffff_ff80),
                        ],
                        ..Default::default()
                    },
                },
            ],
            &contract(&[ByteSpan::ALL]),
        )
    };
    test(8).unwrap();
    assert!(matches!(
        test(7),
        Err(SuperhError::Arms(ArmError::Argument {
            route: 2,
            entry: A,
            ..
        }))
    ));
}

fn window(pc: u32, width: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: ByteSpan::new(pc, width).unwrap(),
        space: 0,
        offset,
    }
}

#[test]
fn private_stack_and_nested_stores_must_avoid_both_prefix_and_table_mirrors() {
    let prefix = code(0x1000, &START);
    let a = code(A, &LEAF);
    // Save PR, call 0x4100 with MOV #80,R4 in the slot, restore PR and return.
    let b = code(B, &[0x4f22, 0xb07d, 0xe450, 0x4f26, 0x000b, 0x0009]);
    let c = code(0x4100, &[0x000b, 0x2412]); // MOV.L R1,@R4 in the RTS slot
    let run = |stack, store, leaf, bound| {
        let windows = [
            window(0x1000, 8, 0x1000),
            window(TABLE, 12, TABLE),
            window(A, 4, A),
            window(B, 12, B),
            window(0x4100, 4, leaf),
            window(0x50, 4, store),
            window(0x7ffc, 4, stack),
        ];
        let readable = [ByteSpan::new(TABLE, 12).unwrap()];
        let writable = [ByteSpan::new(0x50, 4).unwrap()];
        let mut policy = contract(&readable);
        policy.memory.writable = &writable;
        policy.placement.windows = &windows;
        policy.stack_limit = bound;
        verify_sh2_calls(
            &prefix,
            table(),
            &[
                Arm {
                    entry: A,
                    code: &a,
                    contract: Contract::default(),
                },
                Arm {
                    entry: B,
                    code: &b,
                    contract: Contract::default(),
                },
                Arm {
                    entry: 0x4100,
                    code: &c,
                    contract: Contract {
                        requires: &[(Reg(R::R4), 80..=80)],
                        ..Default::default()
                    },
                },
            ],
            &policy,
        )
    };
    let ok = run(0x7ffc, 0x50, 0x4100, 4).unwrap();
    assert_eq!(ok.arms().peak(), 4);
    assert_eq!(ok.arms().proof().calls(B).unwrap()[0].target, 0x4100);
    assert!(matches!(
        run(0x7ffc, 0x50, 0x4100, 3),
        Err(SuperhError::Arms(ArmError::Storage(AliasError::Placement(
            _
        ))))
    ));
    for end in [0x1007, TABLE + 11] {
        assert!(matches!(
            run(0x7ffc, 0x50, end, 4),
            Err(SuperhError::Storage(StorageError::Overlap { .. }))
        ));
        assert!(matches!(
            run(end, 0x50, 0x4100, 4),
            Err(SuperhError::Arms(ArmError::Storage(AliasError::Placement(
                _
            ))))
        ));
        let failure = run(0x7ffc, end, 0x4100, 4).unwrap_err();
        assert!(matches!(
            failure,
            SuperhError::Arms(ArmError::Storage(AliasError::Alias {
                entry: 0x4100, site: 0x4102, address: 0x50, other, ..
            })) if other == end
        ));
    }
}

#[test]
fn four_primary_sh4_modes_read_the_same_little_endian_bytes() {
    use sh4::{
        FpscrState, FpuPrecision::*, FpuTransferSize, GeneralRegisterLocation as G, Location,
        Register,
    };
    let readable = [ByteSpan::new(TABLE, 12).unwrap()];
    for precision in [Single, Double] {
        for size in [FpuTransferSize::Single, FpuTransferSize::Pair] {
            let mode = FpscrState::new(precision, size);
            let place = |pc: u32, raw: &[u16]| {
                raw.iter()
                    .enumerate()
                    .map(|(i, &w)| (pc + 2 * i as u32, sh4::decode_word(w, mode).unwrap()))
                    .collect::<Vec<_>>()
            };
            let a = place(A, &LEAF);
            let b = place(B, &LEAF);
            let prefix = place(0x1000, &[0x4008, 0x023e, 0x422b, 0x6023]); // MOV R2,R0
            let local = verify_sh4_prefix(
                &prefix,
                mode,
                SuperhTable {
                    base_register: Register::R3,
                    base: TABLE,
                    bytes: &LE,
                    destinations: &ORDERS,
                },
                None,
                &Policy {
                    readable: &readable,
                    ..Default::default()
                },
            )
            .unwrap();
            assert!(local.cases().eq(ORDERS));
            assert_eq!(
                local.arm_input(1, Location::General(G::Primary(Register::R0))),
                Some(B)
            );
            let run = |bytes: &[u8], profile, a: &[(u32, sh4::Instruction)]| {
                verify_sh4_calls(
                    &prefix,
                    profile,
                    SuperhTable {
                        base_register: Register::R3,
                        base: TABLE,
                        bytes,
                        destinations: &ORDERS,
                    },
                    &[
                        Arm {
                            entry: A,
                            code: a,
                            contract: Contract::default(),
                        },
                        Arm {
                            entry: B,
                            code: &b,
                            contract: Contract::default(),
                        },
                    ],
                    &contract(&readable),
                )
            };
            let proof = run(&LE, mode, &a).unwrap();
            let banked = |n| Location::General(G::Banked(sh4::BankedRegister::new(n).unwrap()));
            assert!(!proof.reads_input(banked(3)));
            assert!(!proof.may_write(banked(2)));
            assert!(proof.reads_input(Location::General(G::CurrentUnknown(Register::R3))));
            assert!(proof.may_write(Location::General(G::CurrentUnknown(Register::R2))));
            assert_eq!(
                proof.arm_input(1, Location::General(G::Primary(Register::R0))),
                Some(B)
            );
            assert!(matches!(
                run(&BE, mode, &a),
                Err(SuperhError::Destination {
                    selector: 0,
                    actual: 0x0030_0000
                })
            ));
            // FADD and FMOV register forms depend independently on PR
            // and SZ. PR=SZ=1 reserves FPU operations (FPSCR, p.125).
            if precision == Double && size == FpuTransferSize::Pair {
                assert!(sh4::decode_word(0xf420, mode).is_err());
                assert!(sh4::decode_word(0xf42c, mode).is_err());
                continue;
            }
            let float = place(A, &[0xf420, 0xf42c, 0x000b, 0x0009]);
            run(&LE, mode, &float).unwrap();
            let other_pr = if precision == Single { Double } else { Single };
            let other_sz = match size {
                FpuTransferSize::Single => FpuTransferSize::Pair,
                FpuTransferSize::Pair => FpuTransferSize::Single,
            };
            assert!(run(&LE, FpscrState::new(other_pr, size), &float).is_err());
            assert!(run(&LE, FpscrState::new(precision, other_sz), &float).is_err());
        }
    }
}
