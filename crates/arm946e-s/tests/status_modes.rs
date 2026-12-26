// ARM DDI 0210C sections 2.5-2.7 and ARM DDI 0100I A4.1.21-22,
// A4.1.35, A4.1.38-39 (including table A4-1), A4.1.98.
// DDI 0100E A4-62 also specifies the four-bit field mask for MSR immediate.
use arm7tdmi::{
    AnalysisPoint as P, Arm7TdmiArm as V4, ControlBit, Flag, InstructionSemantics, Location as L,
    ProcessorMode::{self as M, *},
    StatusField as B, StatusLocation as S,
};
use arm946e_s::Arm946EsArm as V5;
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics, StorageRelation};

fn both(word: u32, m: M) -> [Option<InstructionSemantics>; 2] {
    let bytes = word.to_le_bytes();
    let p = P::arm(0x1000, m);
    [
        V4::decode_with_semantics(&bytes, &p).ok().map(|d| d.1),
        V5::decode_with_semantics(&bytes, &p).ok().map(|d| d.1),
    ]
}

#[test]
fn status_transfers_exclude_pc_but_accept_nonempty_immediate_masks() {
    for w in [
        0xe10f_f000u32,
        0xe14f_f000,
        0xe121_f00f,
        0xe168_f00f,
        0xe320_f013,
    ] {
        assert!(
            arm7tdmi::decode_arm_bytes(&w.to_le_bytes()).is_err(),
            "{w:#x}"
        );
        assert!(
            arm946e_s::decode_arm_bytes(&w.to_le_bytes()).is_err(),
            "{w:#x}"
        );
    }
    for mask in 1..16 {
        let bytes = (0xe320_f013u32 | mask << 16).to_le_bytes();
        let i = arm7tdmi::decode_arm_bytes(&bytes).unwrap();
        assert_eq!(arm7tdmi::encode_arm_bytes(&i).unwrap(), bytes);
        let i = arm946e_s::decode_arm_bytes(&bytes).unwrap();
        assert_eq!(arm946e_s::encode_arm_bytes(&i).unwrap(), bytes);
    }
}

#[test]
fn only_exception_modes_have_saved_status_and_user_bank_forms() {
    for w in [
        0xe14f_0000,
        0xe169_f002,
        0xe1b0_f00e,
        0xe8d3_2000,
        0xe8c3_4000,
        0xe8d3_8000,
    ] {
        for m in [User, System, Fiq, Irq, Supervisor, Undefined, Abort] {
            assert_eq!(
                both(w, m).map(|f| f.is_some()),
                [!matches!(m, User | System); 2],
                "{w:#x} {m:?}"
            );
        }
    }
}

#[test]
fn privileged_control_write_preserves_instruction_state_and_user_writes_are_ignored() {
    for (m, next) in [(Irq, Unknown), (System, Unknown), (User, User)] {
        for f in both(0xe121_f000, m).map(Option::unwrap) {
            assert_eq!(f.control_flow.fallthrough, Some(P::arm(0x1004, next)));
            assert!(!f.may_write::<V4>(&L::ControlBit(ControlBit::ThumbState)));
            assert_eq!(
                f.may_write::<V4>(&L::StatusField {
                    status: S::Current,
                    field: B::Control
                }),
                m != User
            );
        }
    }
    for f in both(0xe121_f000, Unknown).map(Option::unwrap) {
        assert!(
            f.location_accesses
                .iter()
                .any(|x| x.kind == AccessKind::Write
                    && x.occurrence == AccessOccurrence::Conditional)
        );
    }
}

#[test]
fn immediate_mode_changes_fold_only_when_defined_and_certain() {
    for (w, old, next) in [
        (0xe321_f0d3, System, Some(Supervisor)),
        (0xe321_f0d3, User, Some(User)),
        (0x1321_f0d3, System, Some(Unknown)),
        (0x1321_f0d3, Supervisor, Some(Supervisor)),
        (0xe321_f033, System, None),
        (0xe321_f000, Irq, None),
        (0xe361_f033, Irq, Some(Irq)),
    ] {
        assert_eq!(
            both(w, old).map(|x| x.and_then(|f| f.control_flow.fallthrough)),
            [next.map(|m| P::arm(0x1004, m)); 2],
            "{w:#x} {old:?}"
        );
    }
}

#[test]
fn flag_write_depends_on_the_implemented_status_bits() {
    let [v4, v5] = both(0xe12f_f000, Irq).map(Option::unwrap);
    for f in [&v4, &v5] {
        assert!(f.may_write::<V4>(&L::Flag(Flag::Carry)));
        for field in [B::Extension, B::Status] {
            assert!(!f.may_write::<V4>(&L::StatusField {
                status: S::Current,
                field
            }));
        }
    }
    assert!(!v4.may_write::<V4>(&L::Flag(Flag::Saturation)));
    assert!(v5.may_write::<V5>(&L::Flag(Flag::Saturation)));
    // 2 ROR 6 = Q (bit 27). On ARMv4T this is an unallocated bit.
    assert_eq!(both(0xe328_f302, Irq).map(|x| x.is_some()), [false, true]);
}

#[test]
fn unresolved_saved_status_can_alias_an_exception_bank() {
    let saved = L::Status(S::SavedUnknown);
    let irq = L::StatusField {
        status: S::Saved(Irq),
        field: B::Flags,
    };
    assert_eq!(V4::storage_relation(&saved, &irq), StorageRelation::Unknown);
    assert_eq!(V5::storage_relation(&irq, &saved), StorageRelation::Unknown);
    assert_eq!(
        V4::storage_relation(
            &L::StatusField {
                status: S::SavedUnknown,
                field: B::Control
            },
            &irq
        ),
        StorageRelation::Disjoint
    );
}

// A2.4 and A4 MSR. At a handler join the current mode selects both
// the banked LR and the saved status used by SUBS pc,lr,#4.
#[test]
fn handler_return_requires_a_single_mode_with_saved_status_at_the_join() {
    use typed_isa_core::{
        FlowError, FlowGraph,
        HandlerExit::ExceptionReturn,
        PathAction::{Continue, Exit},
        PathError,
    };
    let modes = [
        (0x10, User),
        (0x1f, System),
        (0x11, Fiq),
        (0x12, Irq),
        (0x13, Supervisor),
        (0x17, Abort),
        (0x1b, Undefined),
    ];
    for (left, a) in modes {
        for (right, b) in modes {
            // Conditional branch to the other MSR, then join at a NOP.
            let words = [
                0x0a00_0001u32,
                0xe321_f0c0 | left,
                0xea00_0000,
                0xe321_f0c0 | right,
                0xe1a0_0000,
                0xe25e_f004,
            ];
            macro_rules! check {
                ($cpu:ty,$decode:path) => {{
                    let code: Vec<_> = words
                        .iter()
                        .enumerate()
                        .map(|(i, w)| (i as u32 * 4, $decode(&w.to_le_bytes()).unwrap()))
                        .collect();
                    let result = FlowGraph::<$cpu>::verify_handler_paths(
                        &code,
                        P::arm(0, Irq),
                        |_, _| false,
                        (),
                        &[(5, ExceptionReturn)],
                        |s, _| {
                            if s.index >= 4 {
                                assert_eq!(s.point.mode, a);
                            }
                            Ok::<_, ()>(if s.index == 5 { Exit } else { Continue })
                        },
                    );
                    if a != b {
                        assert!(
                            matches!(result, Err(PathError::Flow(FlowError::ConflictingEntry(4)))),
                            "{a:?} {b:?}: {result:?}"
                        );
                    } else if matches!(a, User | System) {
                        assert!(matches!(
                            result,
                            Err(PathError::Flow(FlowError::Semantics(_)))
                        ));
                    } else {
                        result.unwrap();
                    }
                }};
            }
            check!(V4, arm7tdmi::decode_arm_bytes);
            check!(V5, arm946e_s::decode_arm_bytes);
        }
    }
}
