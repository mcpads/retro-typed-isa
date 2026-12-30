//! Invalid declarations cannot provide a result for any entry.
use program_analysis::{RegisterValue::*, calls::*};
use psx_r3000a::{
    Instruction as I,
    Location::{self as L, Gpr},
    Register as R,
};
use typed_isa_core::PathError;

const RET: I = I::Jr { rs: R::RA };
const ARG: L = Gpr(R::A0);
const OUT: L = Gpr(R::V0);
fn add(rt: R, rs: R, immediate: i16) -> I {
    I::Addiu { rt, rs, immediate }
}
fn sp(n: i16) -> I {
    add(R::SP, R::SP, n)
}
fn copy(rd: R, rs: R) -> I {
    add(rd, rs, 0)
}
fn routine(origin: u32, ins: impl IntoIterator<Item = I>) -> Vec<(u32, I)> {
    ins.into_iter()
        .enumerate()
        .map(|(i, op)| (origin + i as u32 * 4, op))
        .collect()
}

#[test]
fn reject_unsupported_conflicting_and_empty_declarations() {
    let ret = routine(0, [RET, I::nop()]);
    let invalid = |c: Contract<'_, L>| {
        matches!(
            verify_psx(&[Function::new(0, &ret, c)], 8, |_| false),
            Err(Error::Contract(0))
        )
    };
    assert!(invalid(Contract {
        stack_arguments: 3,
        ..Default::default()
    }));
    assert!(invalid(Contract {
        stack_arguments: u32::MAX - 3,
        ..Default::default()
    }));
    assert!(invalid(Contract {
        preserves: &[ARG, ARG],
        ..Default::default()
    }));
    assert!(invalid(Contract {
        requires: &[(ARG, 0..=1), (ARG, 0..=1)],
        ..Default::default()
    }));
    assert!(invalid(Contract {
        preserves: &[ARG],
        requires: &[(ARG, 0..=7)],
        ..Default::default()
    }));
    assert!(invalid(Contract {
        preserves: &[ARG],
        returns: &[(ARG, Constant(1))],
        ..Default::default()
    }));
    assert!(invalid(Contract {
        returns: &[(ARG, Unknown)],
        ..Default::default()
    }));
    assert!(invalid(Contract {
        returns: &[(ARG, UnsignedRange { min: 9, max: 7 })],
        ..Default::default()
    }));
    assert!(invalid(Contract {
        returns: &[(
            OUT,
            EntryOffset {
                base: Gpr(R::SP),
                offset: 0
            }
        )],
        ..Default::default()
    }));
    for l in [Gpr(R::ZERO), Gpr(R::SP), Gpr(R::RA), L::Lo] {
        assert!(invalid(Contract {
            requires: &[(l, 0..=7)],
            ..Default::default()
        }));
        assert!(invalid(Contract {
            returns: &[(l, Constant(1))],
            ..Default::default()
        }));
    }
    assert!(matches!(
        verify_psx(&[Function::external(8, Contract::default())], 8, |_| false),
        Err(Error::Configuration)
    ));
    for align in [0, 2, 6, 12] {
        assert!(matches!(
            verify_psx(
                &[Function::new(0, &ret, Contract::default())],
                align,
                |_| false
            ),
            Err(Error::Configuration)
        ));
    }
}

#[test]
fn each_instruction_has_one_owner_and_every_call_requires_an_entry() {
    let body = routine(0, [I::Jal { target: 0x100 }, I::nop(), RET, I::nop()]);
    let root = || Function::new(0, &body, Contract::default());
    for at in [0, 1, 4, 8] {
        assert!(matches!(
            verify_psx(
                &[root(), Function::external(at, Contract::default())],
                4,
                |_| false
            ),
            Err(Error::Inventory(_))
        ));
    }
    assert!(matches!(
        verify_psx(
            &[root(), Function::new(4, &body[1..], Contract::default())],
            4,
            |_| false
        ),
        Err(Error::Inventory(4))
    ));
    let leaf = routine(0xfc, [I::nop(), RET, I::nop()]);
    assert!(matches!(
        verify_psx(
            &[root(), Function::new(0xfc, &leaf, Contract::default())],
            4,
            |_| false
        ),
        Err(Error::Path {
            source: PathError::Rejected(1, _),
            ..
        })
    ));
    let dead = routine(0, [RET, I::nop(), RET, I::nop()]);
    assert!(matches!(
        verify_psx(&[Function::new(0, &dead, Contract::default())], 4, |_| {
            false
        }),
        Err(Error::Path {
            source: PathError::Unreachable(2),
            ..
        })
    ));
    let jump = routine(0, [I::J { target: 0xfc }, I::nop()]);
    assert!(
        verify_psx(
            &[
                Function::new(0, &jump, Contract::default()),
                Function::new(0xfc, &leaf, Contract::default())
            ],
            4,
            |_| false
        )
        .is_err()
    );
}

#[test]
fn mutually_assumed_preservation_cannot_certify_a_recursive_component() {
    let wrap = |pc, target| {
        routine(
            pc,
            [
                sp(-8),
                I::Sw {
                    rt: R::RA,
                    base: R::SP,
                    offset: 4,
                },
                I::Jal { target },
                I::nop(),
                I::Lw {
                    rt: R::RA,
                    base: R::SP,
                    offset: 4,
                },
                sp(8),
                RET,
                I::nop(),
            ],
        )
    };
    let a = wrap(0, 0x200);
    let b = wrap(0x200, 0);
    assert!(matches!(
        verify_psx(
            &[
                Function::new(0, &a, Contract::default()),
                Function::new(0x200, &b, Contract::default())
            ],
            8,
            |_| false
        ),
        Err(Error::Recursion)
    ));
}

#[test]
fn repeated_calls_share_a_callee_but_use_their_own_depths() {
    let outer = routine(
        0,
        [
            copy(R::S0, R::RA),
            sp(-48),
            sp(32),
            I::Jal { target: 0x100 },
            I::nop(),
            sp(-8),
            I::Jal { target: 0x100 },
            sp(-8),
            copy(R::RA, R::S0),
            RET,
            sp(32),
        ],
    );
    let inner = routine(0x100, [sp(-24), RET, sp(24)]);
    let proof = verify_psx(
        &[
            Function::new(
                0x100,
                &inner,
                Contract {
                    preserves: &[Gpr(R::S0)],
                    ..Default::default()
                },
            ),
            Function::new(0, &outer, Contract::default()),
        ],
        8,
        |_| false,
    )
    .unwrap();
    assert!(proof.reachable(0).unwrap().eq([0, 0x100]));
    assert_eq!(
        proof
            .calls(0)
            .unwrap()
            .iter()
            .map(|v| v.depth)
            .collect::<Vec<_>>(),
        [16, 32]
    );
    assert_eq!(proof.stack(0).unwrap().local(), 48);
    assert_eq!(proof.stack(0).unwrap().bound(), Some(56));
}

#[test]
fn allow_only_designated_non_stack_stores() {
    let code = routine(
        0,
        [
            add(R::T0, R::ZERO, 1024),
            RET,
            I::Sw {
                rt: R::A0,
                base: R::T0,
                offset: 4,
            },
        ],
    );
    let root = || Function::new(0, &code, Contract::default());
    assert!(matches!(
        verify_psx(&[root()], 8, |_| false),
        Err(Error::Path {
            source: PathError::Rejected(2, _),
            ..
        })
    ));
    verify_psx(&[root()], 8, |s| {
        let L::Memory(memory) = s.location else {
            return false;
        };
        let base = s.before.get(&Gpr(memory.base));
        let actual = base.access_span(memory.displacement.into(), memory.byte_len.into());
        s.pc == 8 && actual == program_analysis::ByteSpan::new(1028, 4)
    })
    .unwrap();
}

#[test]
fn unsigned_load_and_comparison_bounds_require_ready_results_and_valid_widths() {
    let verify = |op, claim| {
        let code = routine(0, [op, RET, I::nop()]);
        verify_psx(
            &[Function::new(
                0,
                &code,
                Contract {
                    returns: &[(OUT, claim)],
                    ..Default::default()
                },
            )],
            4,
            |_| false,
        )
        .is_ok()
    };
    let byte = I::Lbu {
        rt: R::V0,
        base: R::A0,
        offset: 0,
    };
    let half = I::Lhu {
        rt: R::V0,
        base: R::A0,
        offset: 0,
    };
    let range = |max| UnsignedRange { min: 0, max };
    assert!(verify(byte.clone(), range(255)));
    assert!(!verify(byte, range(254)));
    assert!(verify(half.clone(), range(65535)));
    assert!(!verify(half, range(255)));
    assert!(!verify(
        I::Lb {
            rt: R::V0,
            base: R::A0,
            offset: 0
        },
        range(255)
    ));
    for op in [
        I::Slt {
            rd: R::V0,
            rs: R::A0,
            rt: R::A1,
        },
        I::Sltu {
            rd: R::V0,
            rs: R::A0,
            rt: R::A1,
        },
        I::Slti {
            rt: R::V0,
            rs: R::A0,
            immediate: -1,
        },
        I::Sltiu {
            rt: R::V0,
            rs: R::A0,
            immediate: -1,
        },
    ] {
        assert!(verify(op.clone(), range(1)));
        assert!(!verify(op, Constant(0)));
    }
    assert!(verify(
        I::Slti {
            rt: R::V0,
            rs: R::ZERO,
            immediate: -1
        },
        Constant(0)
    ));
    assert!(verify(
        I::Sltiu {
            rt: R::V0,
            rs: R::ZERO,
            immediate: -1
        },
        Constant(1)
    ));
}

#[test]
fn word_call_literals_keep_unsigned_addresses_without_type_annotations() {
    // A generic address parameter on the word API would default these
    // literals to i32 before the caller has compared the two addresses.
    let edge = program_analysis::calls::Call {
        site: 0x8000_0000,
        target: 0x8000_0100,
        depth: 8,
    };
    assert!(edge.site < edge.target);
}
