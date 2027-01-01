//! Manual examples and result partitions in verification/counted-branches.md.
//! Edges are addressed by their original indices, independent of graph order.
#![cfg(any(feature = "z80-core", feature = "sm83-core", feature = "m68000-core"))]
use program_analysis::{ByteSpan, RegisterAnalysis, memory::Policy};

#[cfg(feature = "z80-core")]
mod zilog {
    use super::*;
    use z80::{
        ByteRegister::B,
        Condition, Instruction as I,
        Location::{ByteRegister as R, StackPointer},
        Z80,
    };

    #[test]
    fn djnz_splits_a_join_by_the_decremented_byte_without_replacing_carry() {
        // Two visits with the same incoming flags. Carry remains set.
        let code = [
            (0, I::Scf),
            (1, I::LdRImm(z80::ByteOperand::B, 2)),
            (3, I::Djnz(-2)),
            (5, I::JpCond(Condition::C, 10)),
            (8, I::LdDEA),
            (10, I::Nop),
        ];
        let base = RegisterAnalysis::<Z80>::analyze(&code, 0, &[R(B)]).unwrap();
        let a = base.guarded();
        assert_eq!(a.values_before(2, &R(B)), Some(vec![1, 2]));
        assert_eq!(a.branch_taken(2), None);
        assert_eq!(a.values_before(3, &R(B)), Some(vec![0]));
        assert_eq!(a.branch_taken(3), Some(true));
        a.verify_memory(&Policy::default()).unwrap();
    }

    #[test]
    fn zero_wraps_and_missing_b_allows_both_edges() {
        let code = [(0, I::Djnz(2)), (2, I::LdDEA), (4, I::Nop)];
        let base =
            RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &[R(B)], &[(R(B), 0)]).unwrap();
        let a = base.guarded();
        assert_eq!(a.branch_taken(0), Some(true));
        assert_eq!(a.values_after(0, &R(B)), Some(vec![255]));
        assert!(!a.reachable(1));
        let base = RegisterAnalysis::<Z80>::analyze(&code, 0, &[]).unwrap();
        let a = base.guarded();
        assert!(a.reachable(1) && a.reachable(2));
        assert!(a.verify_memory(&Policy::default()).is_err());
    }

    #[test]
    fn signed_overflow_is_the_pe_condition_and_only_a_taken_call_writes() {
        // LD A,80h / CP 1 gives signed -129, no borrow, positive residue.
        for (cc, taken) in [
            (Condition::Pe, true),
            (Condition::Po, false),
            (Condition::C, false),
        ] {
            let code = [
                (0, I::LdRImm(z80::ByteOperand::A, 0x80)),
                (2, I::AluImm(z80::AluOperation::Cp, 1)),
                (4, I::CallCond(cc, 0x1234)),
            ];
            let base = RegisterAnalysis::<Z80>::analyze_with_inputs(
                &code,
                0,
                &[R(z80::ByteRegister::A), StackPointer],
                &[(StackPointer, 1)],
            )
            .unwrap();
            let a = base.guarded();
            assert_eq!(a.executes(2), Some(taken));
            assert_eq!(
                a.values_after(2, &StackPointer),
                Some(vec![if taken { 0xffff } else { 1 }])
            );
            let policy = Policy {
                writable: &[ByteSpan::new(0xffff, 1).unwrap()],
                ..Policy::default()
            };
            assert_eq!(a.verify_memory(&policy).is_ok(), !taken);
        }
    }
}

#[cfg(feature = "sm83-core")]
mod game_boy {
    use super::*;
    use sm83::{
        AluOperation::Cp,
        ByteOperand,
        ByteRegister::A,
        Condition, Instruction as I,
        Location::{Register as Reg, StackPointer},
        Sm83,
    };

    #[test]
    fn cp_splits_equal_and_borrow_and_inc_preserves_carry() {
        // An INC of 255 wraps to 0. The preceding borrow must survive.
        let code = [
            (0, I::Load8Immediate(ByteOperand::A, 0x7f)),
            (2, I::AluImmediate(Cp, 0x80)),
            (4, I::Load8Immediate(ByteOperand::A, 255)),
            (6, I::Increment8(ByteOperand::A)),
            (7, I::JumpRelativeIf(Condition::Nz, 5)),
            (9, I::JumpIf(Condition::C, 17)),
            (12, I::Nop),
            (14, I::LoadAddressFromA(0xc001)),
            (17, I::Nop),
        ];
        let base = RegisterAnalysis::<Sm83>::analyze(&code, 0, &[Reg(A)]).unwrap();
        let a = base.guarded();
        assert_eq!(a.flags_before(4), Some(1 << 6));
        assert_eq!(a.branch_taken(4), Some(false));
        assert_eq!(a.branch_taken(5), Some(true));
        a.verify_memory(&Policy::default()).unwrap();
    }

    #[test]
    fn accumulator_rotate_differs_from_cb_rotate_at_zero() {
        for (rotate, z) in [
            (I::RotateLeftCircularA, false),
            (
                I::RotateShift(sm83::RotateShiftOperation::Rlc, ByteOperand::A),
                true,
            ),
        ] {
            let code = [
                (0, rotate),
                (if z { 2 } else { 1 }, I::ReturnIf(Condition::Z)),
            ];
            let base = RegisterAnalysis::<Sm83>::analyze_with_inputs(
                &code,
                0,
                &[Reg(A), StackPointer],
                &[(Reg(A), 0), (StackPointer, 0xffff)],
            )
            .unwrap();
            let a = base.guarded();
            assert_eq!(a.executes(1), Some(z));
            assert_eq!(
                a.values_after(1, &StackPointer),
                Some(vec![if z { 1 } else { 0xffff }])
            );
            let p = Policy {
                readable: &[ByteSpan::new(0xffff, 1).unwrap()],
                ..Policy::default()
            };
            assert_eq!(a.verify_memory(&p).is_ok(), !z);
        }
    }

    #[test]
    fn memory_compare_unknown_preserves_both_successors() {
        let code = [
            (0, I::Alu8(Cp, ByteOperand::IndirectHl)),
            (1, I::JumpRelativeIf(Condition::Z, 1)),
            (3, I::Nop),
            (4, I::Nop),
        ];
        let base = RegisterAnalysis::<Sm83>::analyze(&code, 0, &[Reg(A)]).unwrap();
        let a = base.guarded();
        assert!(a.reachable(2) && a.reachable(3));
        assert_eq!(a.branch_taken(1), None);
        assert!(a.verify_memory(&Policy::default()).is_err());
    }
}

#[cfg(feature = "m68000-core")]
mod motorola {
    use super::*;
    use m68000::{
        AnalysisPoint, CodeLocation, DataRegister, Location as L, Mc68000,
        PrivilegeMode::Supervisor,
    };
    const D0: L = L::DataRegister {
        register: DataRegister::D0,
        byte_len: 4,
    };

    fn analyze(words: &[u16], input: u32) -> RegisterAnalysis<Mc68000> {
        let pc = CodeLocation::new(0x1000);
        let bytes: Vec<_> = words.iter().copied().flat_map(u16::to_be_bytes).collect();
        let code: Vec<_> = m68000::verify_placed_program(&bytes, pc)
            .unwrap()
            .into_iter()
            .map(|p| (p.location, p.instruction))
            .collect();
        RegisterAnalysis::analyze_with_inputs(
            &code,
            AnalysisPoint::new(pc, Supervisor),
            &[D0],
            &[(D0, input)],
        )
        .unwrap()
    }

    #[test]
    fn dbf_exits_only_on_word_underflow_and_keeps_the_upper_half() {
        let base = analyze(&[0x51c8, 0xfffe, 0x4e71], 0x12340001);
        let a = base.guarded();
        assert_eq!(a.values_before(0, &D0), Some(vec![0x12340000, 0x12340001]));
        assert_eq!(a.values_before(1, &D0), Some(vec![0x1234ffff]));
        assert_eq!(a.branch_taken(0), None);
    }

    #[test]
    fn dbeq_true_keeps_the_count_and_flags_and_beq_skips_a_store() {
        // MOVEQ #0,D1 / DBEQ D0,self / BEQ.s +2 / MOVE.B D0,(A0) / NOP
        let base = analyze(
            &[0x7200, 0x57c8, 0xfffe, 0x6702, 0x1080, 0x4e71],
            0x12340003,
        );
        let a = base.guarded();
        assert_eq!(a.branch_taken(1), Some(false));
        assert_eq!(a.values_after(1, &D0), Some(vec![0x12340003]));
        assert_eq!(a.branch_taken(2), Some(true));
        assert!(!a.reachable(3));
        a.verify_memory(&Policy {
            writable: &[ByteSpan::new(0x1000, 1).unwrap()],
            ..Policy::default()
        })
        .unwrap();
    }
}
