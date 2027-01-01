//! Observable register facts from reference/analysis/registers.md.
//! Each arm keeps its own output even after its successor joins other paths.

// The fixtures identify writers by instruction position. The API names
// them by discovery order, which can differ across the arms of a branch.
#[cfg(any(feature = "psx-r3000a-core", feature = "v30"))]
fn nodes<const N: usize>(input_at: impl Fn(usize) -> Option<usize>) -> [usize; N] {
    std::array::from_fn(|input| (0..N).find(|&i| input_at(i) == Some(input)).unwrap())
}

#[cfg(feature = "psx-r3000a-core")]
mod psx {
    use program_analysis::{Definition::*, RegisterAnalysis};
    use psx_r3000a::{Location::Gpr, PsxR3000A, Register as R, decode_word};

    type Facts = RegisterAnalysis<PsxR3000A>;

    fn analyze(words: &[u32]) -> Facts {
        fn send_sync<T: Send + Sync>() {}
        send_sync::<Facts>();
        let code: Vec<_> = words
            .iter()
            .enumerate()
            .map(|(i, &word)| {
                let pc = 4 * i as u32;
                (pc, decode_word(word, pc).unwrap())
            })
            .collect();
        Facts::analyze_with_inputs(
            &code,
            0,
            &[Gpr(R::T0), Gpr(R::T1), Gpr(R::ZERO)],
            &[(Gpr(R::T0), 8)],
        )
        .unwrap()
    }

    #[test]
    fn revisiting_the_entry_closes_the_residues_without_changing_the_seed() {
        // Starting at 8, the loop head sees 8, 1, 2, 3, 0, 1, ... .
        // After the first turn the writers no longer change. The numbers do.
        let f = analyze(&[
            0x2508_0001, // ADDIU t0,t0,1
            0x3108_0003, // ANDI  t0,t0,3
            0x1480_fffd, // BNE   a0,zero,0
            0x3509_0040, // ORI   t1,t0,64 (slot)
        ]);
        let t = Gpr(R::T0);
        assert_eq!(f.entry_constant(&t), Some(8));
        assert_eq!(
            f.before(0, &t).unwrap().definitions,
            [Entry, Write(1)].into()
        );
        assert_eq!(f.before(0, &t).unwrap().constant, None);
        assert_eq!(f.values_before(0, &t).unwrap(), [0, 1, 2, 3, 8]);
        assert_eq!(f.values_after(0, &t).unwrap(), [1, 2, 3, 4, 9]);
        assert_eq!(f.values_after(1, &t).unwrap(), [0, 1, 2, 3]);
        assert_eq!(f.values_after(3, &Gpr(R::T1)).unwrap(), [64, 65, 66, 67]);
        assert_eq!(f.uses(Entry, &t).unwrap(), [0]);
        assert_eq!(f.uses(Write(1), &t).unwrap(), [0, 3]);
    }

    #[test]
    fn only_the_join_loses_its_bound_when_one_arm_adds_a_257th_number() {
        let byte: Vec<u32> = (0..=255).collect();
        let t = Gpr(R::T0);
        for extra in [255, 256] {
            let f = analyze(&[
                0x1480_0002,         // BNE  a0,zero,12
                0x30a8_00ff,         // ANDI t0,a1,255 (slot)
                0x3408_0000 | extra, // ORI  t0,zero,extra
                0x3509_0000,         // ORI  t1,t0,0
            ]);
            let [_, slot, arm, join] = super::nodes(|i| f.graph().input_index(i));
            assert_eq!(f.values_after(slot, &t).unwrap(), byte);
            assert_eq!(f.values_before(arm, &t).unwrap(), byte);
            assert_eq!(f.after(arm, &t).unwrap().constant, Some(extra));
            assert_eq!(
                f.before(join, &t).unwrap().definitions,
                [Write(slot), Write(arm)].into()
            );
            assert_eq!(
                f.values_before(join, &t),
                (extra < 256).then_some(byte.as_slice())
            );
        }
    }

    #[test]
    fn only_the_merge_sees_the_forwarded_word_and_the_other_arm_keeps_its_constant() {
        // The branch skips the pair. On the fallthrough path the second
        // load can consume the first, then starts another load delay.
        let f = analyze(&[
            0x1480_0003, // BNE a0,zero,16
            0x3408_0007, // ORI t0,zero,7 (slot)
            0x88a8_0003, // LWL t0,3(a1)
            0x98a8_0000, // LWR t0,0(a1)
            0x3509_0000, // ORI t1,t0,0
            0x3509_0000, // ORI t1,t0,0
        ]);
        let [_, slot, left, right, read, next] = super::nodes(|i| f.graph().input_index(i));
        let t = Gpr(R::T0);
        assert_eq!(f.after(slot, &t).unwrap().constant, Some(7));
        assert_eq!(f.after(left, &t), f.after(slot, &t));
        assert_eq!(
            f.before(right, &t).unwrap().definitions,
            [Write(left)].into()
        );
        assert_eq!(f.values_before(right, &t), None);
        let old = [Write(slot), Write(left)].into();
        assert_eq!(f.after(right, &t).unwrap().definitions, old);
        assert_eq!(f.before(read, &t).unwrap().definitions, old);
        assert_eq!(f.values_before(read, &t), None);
        assert_eq!(
            f.after(read, &t).unwrap().definitions,
            [Write(slot), Write(right)].into()
        );
        assert_eq!(f.uses(Write(right), &t).unwrap(), [next]);
    }
}

#[cfg(feature = "v30")]
#[test]
fn a_partial_write_at_a_join_uses_each_incoming_word_without_replacing_its_origins() {
    use program_analysis::{Definition::Write, RegisterAnalysis};
    use v30::{AnalysisPoint, CodeLocation, InterruptState, Location, Register16, V30};
    let pc = |off| CodeLocation { seg: 2, off };
    let ax = Location::Register16(Register16::AX);
    for lo in [0x41, 0xcd] {
        let code = [
            (pc(0), &[0xb8, 0xcd, 0x12][..]), // MOV AX,12CDh
            (pc(3), &[0x74, 2][..]),          // JE  7
            (pc(5), &[0xb0, lo][..]),         // MOV AL,lo
            (pc(7), &[0xb4, 0xff][..]),       // MOV AH,FFh
        ]
        .map(|(at, bytes)| (at, v30::decode_bytes(bytes).unwrap().instruction));
        let f = RegisterAnalysis::<V30>::analyze(
            &code,
            AnalysisPoint::new(pc(0), InterruptState::Enabled),
            std::slice::from_ref(&ax),
        )
        .unwrap();
        let [word, _, low, high] = nodes(|i| f.graph().input_index(i));
        assert_eq!(f.after(word, &ax).unwrap().constant, Some(0x12cd));
        assert_eq!(
            f.after(low, &ax).unwrap().constant,
            Some(0x1200 | u32::from(lo))
        );
        assert_eq!(
            f.before(high, &ax).unwrap().definitions,
            [Write(word), Write(low)].into()
        );
        assert_eq!(
            f.after(high, &ax).unwrap().definitions,
            [Write(word), Write(low), Write(high)].into()
        );
        assert_eq!(
            f.after(high, &ax).unwrap().constant,
            (lo == 0xcd).then_some(0xffcd)
        );
        let expected: &[u32] = if lo == 0xcd {
            &[0xffcd]
        } else {
            &[0xff41, 0xffcd]
        };
        assert_eq!(f.values_after(high, &ax).unwrap(), expected);
    }
}
