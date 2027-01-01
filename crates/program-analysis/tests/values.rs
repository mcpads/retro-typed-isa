use program_analysis::{
    ByteSpan, ReadyError,
    RegisterValue::{Constant, Unknown},
    ValuePathError, verify_value_paths,
};
use psx_r3000a::{Instruction as P, Location::Gpr, PsxR3000A as Psx, Register as R};
use sh2::{Instruction as H, Location::Register as Reg, Register as S, Sh2};
use typed_isa_core::{PathAction::*, PathError};

#[test]
fn an_ordinary_resume_forgets_even_shared_bits() {
    use program_analysis::KnownBits;
    let r = Reg(S::R9);
    let caller = [
        (0, H::MovImm { rn: S::R9, imm: 48 }),
        (2, H::Bt { disp: 0 }),
        (4, H::MovImm { rn: S::R9, imm: 49 }),
        (6, H::Bsr { disp: 11 }),
        (8, H::Nop),
        (10, H::Rts),
        (12, H::Nop),
    ];
    let merged = std::cell::Cell::new(None);
    verify_value_paths::<Sh2, _, _>(&caller, 0, &[r], (), |step, _, before, after| {
        Ok::<_, ()>(match step.index {
            4 => {
                merged.set(Some((after.get(&r), after.known_bits(&r))));
                ResumeCall
            }
            5 => {
                assert_eq!(before.get(&r), Unknown);
                assert_eq!(before.known_bits(&r), KnownBits::UNKNOWN);
                Continue
            }
            6 => Exit,
            _ => Continue,
        })
    })
    .unwrap();
    let (value, bits) = merged.get().unwrap();
    assert_eq!(value, Unknown);
    assert_eq!(bits.masked(0x30), Some(0x30));
    assert_eq!(bits.masked(0x31), None);
}

#[test]
fn an_entry_base_survives_a_copy_and_later_changes_to_the_source() {
    let code = [
        (
            0,
            H::MovReg {
                rm: S::R3,
                rn: S::R2,
            },
        ),
        (2, H::AddImm { rn: S::R3, imm: 3 }),
        (4, H::AddImm { rn: S::R2, imm: -8 }),
        (
            6,
            H::MovWStore {
                rm: S::R3,
                rn: S::R2,
            },
        ),
        (
            8,
            H::MovWLoad {
                rm: S::R2,
                rn: S::R2,
            },
        ),
        (10, H::Rts),
        (12, H::Nop),
    ];
    let (base, ptr) = (Reg(S::R3), Reg(S::R2));
    verify_value_paths::<Sh2, _, _>(&code, 0, &[base, ptr], (), |step, _, before, after| {
        match step.index {
            3 | 4 => {
                assert_eq!(before.get(&ptr).offset_from(&base), Some(-8));
                assert_eq!(before.get(&base).offset_from(&base), Some(3));
                assert_eq!(before.get(&ptr).offset_from(&ptr), None);
                if step.index == 4 {
                    assert_eq!(after.get(&ptr), Unknown);
                }
            }
            6 => {
                assert_eq!(after.get(&ptr), Unknown);
                return Ok::<_, &str>(Exit);
            }
            _ => {}
        }
        Ok(Continue)
    })
    .unwrap();
}

#[test]
fn arguments_include_the_slot_but_never_leak_through_a_call() {
    let code = [
        (
            0,
            P::Addu {
                rd: R::T0,
                rs: R::A0,
                rt: R::ZERO,
            },
        ),
        (
            4,
            P::Addiu {
                rt: R::A0,
                rs: R::T0,
                immediate: -12,
            },
        ),
        (
            8,
            P::Lui {
                rt: R::A1,
                immediate: 0x8345,
            },
        ),
        (
            12,
            P::Ori {
                rt: R::A1,
                rs: R::A1,
                immediate: 0xfedc,
            },
        ),
        (16, P::Jal { target: 0x800 }),
        (
            20,
            P::Addiu {
                rt: R::A2,
                rs: R::ZERO,
                immediate: 9,
            },
        ),
        (24, P::Jr { rs: R::S0 }),
        (28, P::nop()),
    ];
    let args = [R::A0, R::A1, R::A2, R::T0, R::RA, R::ZERO].map(Gpr);
    verify_value_paths::<Psx, _, _>(&code, 0, &args, (), |step, _, before, after| {
        assert_eq!(after.get(&Gpr(R::ZERO)), Constant(0));
        match step.index {
            5 => {
                assert_eq!(before.get(&Gpr(R::RA)), Constant(24));
                assert_eq!(before.get(&Gpr(R::A2)).constant(), None);
                assert_eq!(after.get(&Gpr(R::A0)).offset_from(&Gpr(R::A0)), Some(-12));
                assert_eq!(after.get(&Gpr(R::A1)), Constant(0x8345_fedc));
                assert_eq!(after.get(&Gpr(R::A2)), Constant(9));
                Ok::<_, &str>(ResumeCall)
            }
            6 => {
                for arg in &args[..5] {
                    assert_eq!(before.get(arg), Unknown);
                }
                Ok(Continue)
            }
            7 => Ok(Exit),
            _ => Ok(Continue),
        }
    })
    .unwrap();
}

#[test]
fn a_late_arrival_rechecks_the_exit_but_preserves_unrelated_values() {
    let mut code = [
        (0, H::MovImm { rn: S::R2, imm: 12 }),
        (2, H::Bt { disp: 3 }),
        (4, H::Nop),
        (6, H::Nop),
        (8, H::AddImm { rn: S::R2, imm: 1 }),
        (10, H::Nop),
        (12, H::Nop),
        (14, H::Rts),
        (16, H::Nop),
    ];
    let (arg, base) = (Reg(S::R2), Reg(S::R1));
    let check = |code: &[_]| {
        verify_value_paths::<Sh2, _, _>(code, 0, &[arg, base], (), |step, _, _, after| {
            if step.index != 8 {
                return Ok(Continue);
            }
            assert_eq!(after.get(&base).offset_from(&base), Some(0));
            if after.get(&arg) != Constant(12) {
                return Err("wrong argument");
            }
            Ok(Exit)
        })
    };
    assert!(matches!(
        check(&code),
        Err(ValuePathError::Path(PathError::Rejected(
            8,
            ReadyError::Policy("wrong argument")
        )))
    ));
    code[6].1 = code[0].1;
    check(&code).unwrap();
    code[6].1 = H::Nop;
    code[4].1 = H::Nop;
    check(&code).unwrap();
}

#[test]
fn a_backedge_loses_changed_values_but_never_merges_path_obligations() {
    let code = [
        (0, H::Bt { disp: 2 }),
        (2, H::AddImm { rn: S::R1, imm: 1 }),
        (4, H::Bra { disp: -4 }),
        (6, H::Nop),
        (8, H::Rts),
        (10, H::Nop),
    ];
    let base = Reg(S::R1);
    let check = |count| {
        verify_value_paths::<Sh2, _, _>(&code, 0, &[base], false, |step, saved, before, _| {
            if step.index == 1 && count {
                *saved = true;
            }
            if step.index == 5 {
                if before.get(&base).offset_from(&base) != Some(0) {
                    return Err("modified");
                }
                return Ok(Exit);
            }
            Ok(Continue)
        })
    };
    assert!(matches!(
        check(false),
        Err(ValuePathError::Path(PathError::Rejected(5, _)))
    ));
    assert!(matches!(
        check(true),
        Err(ValuePathError::Path(PathError::Conflict(0)))
    ));
}

#[test]
fn pending_loads_still_reject_use_and_escape_even_without_tracking() {
    let load = P::Lw {
        rt: R::A0,
        base: R::SP,
        offset: 12,
    };
    let call = P::Jal { target: 0x800 };
    let ret = P::Jr { rs: R::RA };
    let check = |code: &[_]| {
        verify_value_paths::<Psx, _, _>(code, 0, &[], (), |step, _, _, _| {
            Ok::<_, &str>(match step.slot_owner {
                Some(0) => ResumeCall,
                Some(2) => Exit,
                _ => Continue,
            })
        })
    };
    let copy = P::Addu {
        rd: R::T0,
        rs: R::A0,
        rt: R::ZERO,
    };
    assert!(matches!(
        check(&[
            (0, load.clone()),
            (4, copy),
            (8, ret.clone()),
            (12, P::nop())
        ]),
        Err(ValuePathError::Path(PathError::Rejected(
            1,
            ReadyError::PendingAccess(_)
        )))
    ));
    assert!(matches!(
        check(&[(0, call), (4, load), (8, ret), (12, P::nop())]),
        Err(ValuePathError::Path(PathError::Rejected(
            1,
            ReadyError::PendingBoundary(_)
        )))
    ));
}

#[test]
fn zero_extension_bounds_an_untracked_input_and_a_possible_wrap_loses_it() {
    let code = [
        (
            0,
            H::ExtuB {
                rm: S::R3,
                rn: S::R0,
            },
        ),
        (2, H::AddImm { rn: S::R0, imm: 2 }),
        (
            4,
            H::ExtuW {
                rm: S::R3,
                rn: S::R0,
            },
        ),
        (6, H::AndImm { imm: 7 }),
        (8, H::AddImm { rn: S::R0, imm: -1 }),
        (10, H::Rts),
        (12, H::Nop),
    ];
    let index = Reg(S::R0);
    let check = |tracked: &[_]| {
        verify_value_paths::<Sh2, _, _>(&code, 0, tracked, (), |step, _, before, after| {
            assert_eq!(before.get(&Reg(S::R3)), Unknown);
            let expected = match step.index {
                0 => Some(0..=255),
                1 => Some(2..=257),
                2 => Some(0..=65535),
                3 => Some(0..=7),
                _ => None,
            };
            assert_eq!(after.get(&index).unsigned_range(), expected);
            Ok::<_, &str>(if step.index == 6 { Exit } else { Continue })
        })
    };
    check(&[index]).unwrap();
    assert!(matches!(
        check(&[index, index]),
        Err(ValuePathError::Register(1))
    ));
}

#[test]
fn the_last_byte_of_every_possible_access_must_fit() {
    let table = ByteSpan::new(0x1000, 32).unwrap();
    let check = |immediate, width| {
        let code = [
            (
                0,
                P::Andi {
                    rt: R::T0,
                    rs: R::A0,
                    immediate,
                },
            ),
            (4, P::Jr { rs: R::RA }),
            (8, P::nop()),
        ];
        verify_value_paths::<Psx, _, _>(&code, 0, &[Gpr(R::T0)], (), |step, _, _, after| {
            if step.index != 2 {
                return Ok(Continue);
            }
            let indices = after.get(&Gpr(R::T0)).unsigned_range().ok_or("no index")?;
            let span = ByteSpan::indexed(0x1000, indices, 4, width).ok_or("overflow")?;
            if !table.contains(span) {
                return Err("outside table");
            }
            Ok(Exit)
        })
    };
    check(7, 4).unwrap();
    for error in [check(7, 5), check(8, 1)] {
        assert!(matches!(
            error,
            Err(ValuePathError::Path(PathError::Rejected(
                2,
                ReadyError::Policy("outside table")
            )))
        ));
    }
}

#[test]
fn shifted_indices_do_not_silently_wrap() {
    let code = [
        (
            0,
            P::Srl {
                rd: R::T0,
                rt: R::A0,
                shift: 24,
            },
        ),
        (
            4,
            P::Sll {
                rd: R::T0,
                rt: R::T0,
                shift: 2,
            },
        ),
        (
            8,
            P::Sll {
                rd: R::T0,
                rt: R::T0,
                shift: 23,
            },
        ),
        (12, P::Jr { rs: R::RA }),
        (16, P::nop()),
    ];
    let index = Gpr(R::T0);
    verify_value_paths::<Psx, _, _>(&code, 0, &[index], (), |step, _, _, after| {
        let expected = match step.index {
            0 => Some(0..=255),
            1 => Some(0..=1020),
            _ => None,
        };
        assert_eq!(after.get(&index).unsigned_range(), expected);
        Ok::<_, &str>(if step.index == 4 { Exit } else { Continue })
    })
    .unwrap();
}

#[test]
fn signed_displacements_check_both_ends_of_the_interval() {
    use program_analysis::RegisterValue as V;
    let indices: V<()> = V::UnsignedRange { min: 3, max: 9 };
    assert_eq!(indices.access_span(-3, 4), ByteSpan::new(0, 10));
    assert_eq!(indices.access_span(-4, 1), None);
    assert_eq!(indices.access_span(0, 0), None);
    let high: V<()> = V::UnsignedRange {
        min: u32::MAX - 8,
        max: u32::MAX - 1,
    };
    assert_eq!(high.access_span(1, 1).unwrap().last(), u32::MAX);
    assert_eq!(high.access_span(2, 1), None);
    assert_eq!(high.access_span(1, 2), None);
    assert_eq!(V::<()>::Unknown.access_span(0, 1), None);
    assert_eq!(
        V::EntryOffset {
            base: (),
            offset: 1
        }
        .access_span(0, 1),
        None
    );
}

#[test]
fn spans_include_the_last_address_but_never_wrap() {
    let last = u32::MAX;
    let pair = ByteSpan::new(last - 1, 2).unwrap();
    assert_eq!(pair.last(), last);
    assert_eq!(pair.first(), last - 1);
    assert!(pair.overlaps(ByteSpan::new(last, 1).unwrap()));
    assert!(!pair.overlaps(ByteSpan::new(last - 2, 1).unwrap()));
    assert_eq!(ByteSpan::new(last, 2), None);
    assert_eq!(ByteSpan::new(0, 0), None);
    assert_eq!(ByteSpan::indexed(0, 0..=1, 0, 2), None);
    assert_eq!(ByteSpan::indexed(0, 0..=1, 1, 0), None);
    assert_eq!(
        ByteSpan::indexed(0, std::ops::RangeInclusive::new(2, 1), 1, 1),
        None
    );
    assert_eq!(ByteSpan::indexed(last, 1..=1, 1, 1), None);
    assert_eq!(ByteSpan::indexed(0, 1..=last, 2, 1), None);
    assert_eq!(ByteSpan::indexed(0, 0..=last, 1, 2), None);
    assert_eq!(ByteSpan::indexed(0, last - 1..=last, 1, 1), Some(pair));
}
