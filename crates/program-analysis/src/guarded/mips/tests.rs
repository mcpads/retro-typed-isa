use super::Guard;
use crate::{RegisterAnalysis, memory::Policy};

// The structural graph has already collapsed these branches to a
// single arm. They remain recognizable even without tracked inputs.
#[test]
fn fixed_integer_predicates_need_no_register_bindings() {
    for (word, taken) in [
        (0x1084_0002, true),  // BEQ a0,a0
        (0x1484_0002, false), // BNE a0,a0
        (0x0400_0002, false), // BLTZ zero
        (0x0401_0002, true),  // BGEZ zero
        (0x1800_0002, true),  // BLEZ zero
        (0x1c00_0002, false), // BGTZ zero
        (0x0410_0002, false), // BLTZAL zero
        (0x0411_0002, true),  // BGEZAL zero
    ] {
        #[cfg(feature = "psx-r3000a-core")]
        {
            use psx_r3000a::{PsxR3000A, decode_word};
            let ins = decode_word(word, 0).unwrap();
            assert!(PsxR3000A::register_branch(&ins));
            assert_eq!(PsxR3000A::branch(&ins, 0, |_| None), Some(taken));
        }
        #[cfg(feature = "allegrex-core")]
        {
            use allegrex::{Allegrex, decode_word};
            let likely = if word >> 26 == 1 { 2 << 16 } else { 16 << 26 };
            for op in [word, word | likely] {
                let ins = decode_word(op, 0).unwrap();
                assert!(Allegrex::register_branch(&ins));
                assert_eq!(Allegrex::branch(&ins, 0, |_| None), Some(taken));
            }
        }
    }
}

// BC1F/T(L) and BVF/T(L) use coprocessor conditions, never GPRs.
#[cfg(feature = "allegrex-core")]
#[test]
fn unsupported_conditions_cannot_remove_a_path() {
    use allegrex::{Allegrex, decode_word};
    for branch in [0x4500_0002, 0x4900_0002] {
        for kind in 0..4 {
            let ins = decode_word(branch | (kind << 16), 0).unwrap();
            assert!(!Allegrex::register_branch(&ins));
            assert_eq!(Allegrex::branch(&ins, 0, |_| Some(1)), None);
        }
    }
}

// PSX-SPX, https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#cop0r16-r31-na
// An absent selector does not change rt and
// leaves no outstanding result to collide with the next instruction.
#[cfg(feature = "psx-r3000a-core")]
#[test]
fn inert_cop0_reads_do_not_start_a_load_delay() {
    use psx_r3000a::{Instruction::*, Location::Gpr, PsxR3000A, Register};
    let rt = Register::T0;
    for rd in 16..=31 {
        let ins = Mfc0 { rt, rd };
        assert_eq!(crate::pending_load(&ins), None, "MFC0 r{rd}");
        let add = Addiu {
            rt,
            rs: rt,
            immediate: 2,
        };
        let code = [(0, ins), (4, add)];
        let base = RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(
            &code,
            0,
            &[Gpr(rt)],
            &[(Gpr(rt), 7)],
        )
        .unwrap();
        assert_eq!(base.guarded().values_after(1, &Gpr(rt)), Some(vec![9]));
    }
    assert_eq!(crate::pending_load(&Mfc0 { rt, rd: 15 }), Some(rt));
}

// IDT R30xx p. 113. An insertion before the load can affect the first
// successor's reads, including at an external continuation.
#[cfg(feature = "psx-r3000a-core")]
#[test]
fn a_delayed_write_does_not_hide_the_next_read_from_scratch_checks() {
    use crate::guarded::ScratchError;
    use psx_r3000a::{Location::Gpr, PsxR3000A, Register, decode_word};
    const LOAD: u32 = 0x8c88_0000; // LW t0,0(a0)
    const READ: u32 = 0x0100_1021; // ADDU v0,t0,zero
    let temp = Gpr(Register::T0);
    let fragment = [decode_word(0x3408_0001, 0).unwrap()]; // ORI t0,zero,1
    let check = |words: &[u32], external: bool| {
        let code: Vec<_> = (0..)
            .step_by(4)
            .zip(words)
            .map(|(pc, &word)| (pc, decode_word(word, pc).unwrap()))
            .collect();
        let base = RegisterAnalysis::<PsxR3000A>::analyze(&code, 0, &[]).unwrap();
        base.verify_scratch_before(0, &fragment, &[], |_, loc| external && *loc == temp)
    };
    let live = Err(ScratchError::Live(0, temp));
    assert_eq!(check(&[LOAD], true), live);
    assert_eq!(check(&[LOAD], false), Ok(()));
    assert_eq!(check(&[LOAD, READ], false), live);
    assert_eq!(check(&[0, LOAD, READ], false), live);
    assert_eq!(check(&[LOAD, 0, READ], true), Ok(()));
    assert_eq!(check(&[LOAD, 0], true), Ok(()));
}

// Only the merge input receives the first result early. With a full
// first transfer, that read observes no bits of the old t0. A partial
// first transfer itself needs the old t0.
#[cfg(feature = "psx-r3000a-core")]
#[test]
fn merge_forwarding_does_not_authorize_splitting_the_pair() {
    use crate::guarded::ScratchError;
    use psx_r3000a::{Instruction, Location::Gpr, PsxR3000A, Register, decode_word};
    let temp = Gpr(Register::T0);
    let fragment = [decode_word(0x3408_0001, 0).unwrap()]; // ORI t0,zero,1
    for (first, second, full) in [
        (0x8808_0003, 0x9808_0001, true),  // LWL 3(zero), LWR 1(zero)
        (0x9808_0000, 0x8808_0002, true),  // LWR 0(zero), LWL 2(zero)
        (0x8808_0002, 0x9808_0001, false), // LWL 2(zero), LWR 1(zero)
        (0x9808_0001, 0x8808_0002, false), // LWR 1(zero), LWL 2(zero)
        // A nonzero base can select a partial transfer. Structural
        // liveness does not depend on the supplied aligned a0 value.
        (0x8888_0003, 0x9888_0001, false), // LWL 3(a0), LWR 1(a0)
    ] {
        let code = [
            (0, decode_word(first, 0).unwrap()),
            (4, decode_word(second, 4).unwrap()),
            (8, Instruction::nop()),
        ];
        let a0 = Gpr(Register::A0);
        let base =
            RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(&code, 0, &[a0], &[(a0, 0x100)])
                .unwrap();
        let first = &base.graph().facts().instructions()[0].semantics;
        assert_eq!(first.may_read::<PsxR3000A>(&temp), !full);
        let expected = if full {
            Ok(())
        } else {
            Err(ScratchError::Live(0, temp))
        };
        assert_eq!(
            base.verify_scratch_before(0, &fragment, &[], |_, _| true),
            expected
        );
        assert_eq!(
            base.verify_scratch_before(1, &[Instruction::nop()], &[temp], |_, _| false),
            Err(ScratchError::Pending {
                site: 1,
                producer: 0,
                location: temp
            })
        );
    }
}

// IDT R30xx Appendix A, MTHI and MTLO. The companion word of a
// potentially unfinished product cannot be taken as a constant.
#[cfg(feature = "psx-r3000a-core")]
#[test]
fn replacing_one_product_word_forgets_the_other() {
    use psx_r3000a::{
        Instruction::*,
        Location::{Gpr, Hi, Lo},
        PsxR3000A, Register,
    };
    let rs = Register::A0;
    for (ins, written, other) in [(Mthi { rs }, Hi, Lo), (Mtlo { rs }, Lo, Hi)] {
        let code = [(0, Multu { rs, rt: rs }), (4, ins), (8, Mflo { rd: rs })];
        let base = RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(
            &code,
            0,
            &[Gpr(rs), Hi, Lo],
            &[(Gpr(rs), u32::MAX)],
        )
        .unwrap();
        let guarded = base.guarded();
        assert_eq!(guarded.values_before(1, &Hi), Some(vec![0xffff_fffe]));
        assert_eq!(guarded.values_before(1, &Lo), Some(vec![1]));
        assert_eq!(guarded.values_before(2, &written), Some(vec![u32::MAX]));
        assert_eq!(guarded.values_before(2, &other), None);
        guarded
            .certificate()
            .check(&base, &Policy::default())
            .unwrap();
    }
}

// MIPS32 Vol. II, MOVZ/MOVN. A false condition retains the old value.
// The two zero-producing aliases exercise the arms separately.
#[cfg(feature = "allegrex-core")]
#[test]
fn moves_keep_the_selected_value_and_forget_disagreement() {
    use allegrex::{
        Allegrex, AnalysisPoint, GeneralRegister as R, Instruction, Location::GeneralRegister as G,
        VfpuPrefixState, decode_word,
    };
    let at = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    let dst = G(R::T0);
    for (word, old, condition, expected) in [
        // MOVZ/MOVN t0,a0,a1
        (0x0085_400a, Some(3), Some(0), Some(7)),
        (0x0085_400a, Some(3), Some(1), Some(3)),
        (0x0085_400b, Some(3), Some(0), Some(3)),
        (0x0085_400b, Some(3), Some(u32::MAX), Some(7)),
        (0x0085_400b, Some(3), None, None),
        (0x0085_400a, Some(7), None, Some(7)),
        (0x00a5_400a, Some(0), None, Some(0)), // MOVZ t0,a1,a1
        (0x0008_400b, None, None, Some(0)),    // MOVN t0,zero,t0
        (0x0000_400a, None, None, Some(0)),    // MOVZ t0,zero,zero
        (0x0080_400b, Some(3), None, Some(3)), // MOVN t0,a0,zero
    ] {
        let code = [(0, decode_word(word, 0).unwrap()), (4, Instruction::Nop)];
        let mut inputs = vec![(G(R::A0), 7)];
        inputs.extend(old.map(|n| (dst, n)));
        inputs.extend(condition.map(|n| (G(R::A1), n)));
        let base = RegisterAnalysis::<Allegrex>::analyze_with_inputs(
            &code,
            at,
            &[G(R::A0), G(R::A1), dst],
            &inputs,
        )
        .unwrap();
        let guarded = base.guarded();
        assert_eq!(
            guarded.values_before(1, &dst),
            expected.map(|n| vec![n]),
            "{word:08x}"
        );
        guarded
            .certificate()
            .check(&base, &Policy::default())
            .unwrap();
    }
}
