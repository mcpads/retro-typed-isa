//! DDI 0100I A7.1.13, .38, .45. Compare a defined two-register
//! product with the word test that controls a protected store.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiThumb, Location, ProcessorMode, Register, decode_thumb_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::AccessKind;

const AT: AnalysisPoint = AnalysisPoint::thumb(0, ProcessorMode::Irq);
fn r(n: u8) -> Location {
    Location::Register(AT.register_location(Register::new(n).unwrap()))
}
fn thumb(words: &[u16], inputs: &[(Location, u32)]) -> RegisterAnalysis<Arm7TdmiThumb> {
    let code: Vec<_> = words
        .iter()
        .enumerate()
        .map(|(i, w)| (2 * i as u32, decode_thumb_bytes(&w.to_le_bytes()).unwrap()))
        .collect();
    RegisterAnalysis::analyze_with_inputs(&code, AT, &[r(0), r(1), r(2), r(3)], inputs).unwrap()
}

#[test]
fn nonzero_input_can_square_to_zero_and_reach_a_protected_byte() {
    // LSLS r1,r0,#0 / MULS r0,r1,r0 / BNE +0 / STR r2,[r3] / BX LR
    let words = [0x0001, 0x4348, 0xd100, 0x601a, 0x4770];
    let p = Policy {
        readable: &[],
        writable: &[ByteSpan::new(0x100, 4).unwrap()],
        protected: &[ByteSpan::new(0x103, 1).unwrap()],
    };
    let denied = Err(Violation::Operand {
        input: 3,
        operand: 0,
        kind: AccessKind::Write,
        reason: Reason::Protected {
            region: 0,
            address: 0x103,
        },
    });
    for (x, product) in [(65536, 0), (65537, 131073)] {
        let a = thumb(&words, &[(r(0), x), (r(3), 0x100)]);
        assert_eq!(a.after(1, &r(0)).unwrap().constant, Some(product));
        assert_eq!(a.verify_memory(&p), denied);
        let g = a.guarded();
        assert_eq!(g.executes(2), Some(true));
        assert_eq!(g.branch_taken(2), Some(product != 0));
        assert_eq!(
            g.verify_memory(&p),
            if product == 0 { denied } else { Ok(()) }
        );
        assert_eq!(g.certificate().check(&a, &p).is_ok(), product != 0);
    }
    let unknown = thumb(&words, &[(r(3), 0x100)]);
    assert_eq!(unknown.guarded().branch_taken(2), None);
    assert_eq!(unknown.guarded().verify_memory(&p), denied);
}

#[test]
fn countdown_requires_the_backedge_before_accepting_a_store_invariant() {
    use program_analysis::memory::CertificateError;
    // CMP r0,#0 / BEQ store / SUBS r0,#1 / B loop / STR r2,[r3] / BX LR
    let a = thumb(
        &[0x2800, 0xd001, 0x3801, 0xe7fb, 0x601a, 0x4770],
        &[(r(0), 2), (r(3), 0x100)],
    );
    let p = Policy {
        readable: &[],
        writable: &[ByteSpan::new(0x100, 4).unwrap()],
        protected: &[],
    };
    let g = a.guarded();
    let at = |input| {
        (0..a.graph().facts().instructions().len())
            .find(|&i| a.graph().input_index(i) == Some(input))
            .unwrap()
    };
    assert_eq!(g.values_before(at(0), &r(0)), Some(vec![0, 1, 2]));
    assert_eq!(g.branch_taken(at(1)), None);
    assert_eq!(g.values_before(at(2), &r(0)), Some(vec![1, 2]));
    assert_eq!(g.values_before(at(4), &r(0)), Some(vec![0]));
    let mut proof = g.certificate();
    proof.check(&a, &p).unwrap();
    // Keep the entry value (2) and the final zero, omit only the
    // intermediate value (1) on the way back to the header.
    for row in &mut proof.states[0] {
        row.values[0].as_mut().unwrap().retain(|&x| x != 1);
    }
    assert!(matches!(
        proof.check(&a, &p),
        Err(CertificateError::MissingSuccessor {
            input: 3,
            successor: 0
        })
    ));
}

#[test]
fn scratch_insertion_checks_the_old_continuation_even_for_untracked_registers() {
    use arm7tdmi::Flag;
    use program_analysis::guarded::ScratchError::*;
    let decode = |w: u16| decode_thumb_bytes(&w.to_le_bytes()).unwrap();
    let square = [decode(0x0001), decode(0x4348)];
    // r1 overwritten before use, then CMP replaces NZCV. BX LR makes
    // every other surviving location live independent of the exit policy.
    let old = thumb(&[0x2100, 0x2a00, 0x4770], &[]);
    old.verify_scratch_before(0, &square, &[r(0)], |_, _| true)
        .unwrap();
    assert_eq!(
        old.verify_scratch_before(0, &square, &[], |_, _| false),
        Err(Live(1, r(0)))
    );
    assert_eq!(
        old.verify_scratch_before(1, &square, &[r(0)], |_, _| false),
        Err(Live(0, r(1)))
    );
    // BNE observes Z before either overwrite. No flag was tracked.
    let branch = thumb(&[0xd100, 0x2100, 0x2100], &[]);
    assert_eq!(
        branch.verify_scratch_before(0, &square, &[r(0)], |_, _| false),
        Err(Live(0, Location::Flag(Flag::Zero)))
    );
    // The final MOVS is outside the original tracked set. A caller can
    // declare demand for r5 at that specific direct exit alone.
    let mov5 = [decode(0x2501)];
    assert_eq!(
        old.verify_scratch_before(3, &mov5, &[], |_, _| false),
        Err(MissingSite(3))
    );
    assert_eq!(
        branch.verify_scratch_before(2, &mov5, &[], |exit, l| exit.location == 6 && *l == r(5)),
        Err(Live(0, r(5)))
    );
    branch
        .verify_scratch_before(2, &mov5, &[], |_, _| false)
        .unwrap();
    assert_eq!(
        old.verify_scratch_before(0, &[decode(0xe000)], &[], |_, _| false),
        Err(NotSequential(0))
    );
    assert!(matches!(
        old.verify_scratch_before(0, &[decode(0x601a)], &[], |_, _| false),
        Err(Unsupported(0, Location::Memory(_)))
    ));
}

#[test]
fn a_typed_square_still_needs_distinct_registers_and_a_dead_carry_on_arm7() {
    use arm7tdmi::{Flag, LowRegister, ThumbAluOperation, ThumbInstruction};
    use program_analysis::guarded::ScratchError;
    // BCS reads C. Both paths replace N and Z. Neither uses r0.
    let words = [0xd200, 0x2100, 0x2101];
    let a = thumb(&words, &[]);
    let mul = |source| ThumbInstruction::Alu {
        operation: ThumbAluOperation::Multiply,
        destination: LowRegister::new(0).unwrap(),
        source: LowRegister::new(source).unwrap(),
    };
    assert_eq!(
        a.verify_scratch_before(0, &[mul(0)], &[r(0)], |_, _| false),
        Err(ScratchError::InvalidInstruction(0))
    );
    assert_eq!(
        a.verify_scratch_before(0, &[mul(1)], &[r(0)], |_, _| false),
        Err(ScratchError::Live(0, Location::Flag(Flag::Carry)))
    );
    #[cfg(feature = "arm946e-s")]
    {
        use arm946e_s::{Arm946EsThumb, ThumbInstruction::Armv4T};
        let code: [_; 3] = std::array::from_fn(|i| {
            let op = decode_thumb_bytes(&words[i].to_le_bytes()).unwrap();
            (i as u32 * 2, Armv4T(op))
        });
        let v5 = RegisterAnalysis::<Arm946EsThumb>::analyze(&code, AT, &[]).unwrap();
        v5.verify_scratch_before(0, &[Armv4T(mul(1))], &[r(0)], |_, _| false)
            .unwrap();
    }
}

#[test]
fn a_read_on_the_provably_untaken_arm_still_counts_before_an_insertion() {
    use program_analysis::guarded::ScratchError::Live;
    // CMP r0,#1, BNE skips MOVS r2,r1, then MOVS r1,#0.
    let a = thumb(&[0x2801, 0xd100, 0x000a, 0x2100], &[(r(0), 2)]);
    assert_eq!(a.guarded().branch_taken(1), Some(true));
    let mov = [decode_thumb_bytes(&0x2103u16.to_le_bytes()).unwrap()];
    assert_eq!(
        a.verify_scratch_before(0, &mov, &[], |_, _| false),
        Err(Live(0, r(1)))
    );
}

// The last byte of the store aliases the high byte of the CMP. A
// permission for the entire logical destination cannot authorize it.
#[test]
fn carry_after_multiply_controls_a_mapped_write_and_its_certificate() {
    use program_analysis::memory::{
        CertificateError, Image, ImageEntry, ImagePart, MappedError, StorageTarget, StorageWindow,
    };
    let code = [(6, 0x601au16), (2, 0x4348), (0, 0x2c01), (4, 0xd200)]
        .map(|(pc, w)| (pc, decode_thumb_bytes(&w.to_le_bytes()).unwrap()));
    let window = |address, n, offset| StorageWindow {
        logical: ByteSpan::new(address, n).unwrap(),
        space: 7,
        offset,
    };
    let windows = [window(0, 8, 0), window(0x100, 3, 8), window(0x103, 1, 1)];
    let locations = [r(0), r(1), r(3), r(4)];
    let inputs = [(r(0), 3), (r(1), 7), (r(3), 0x100), (r(4), 1)];
    let policy = Policy {
        readable: &[],
        writable: &[ByteSpan::new(0x100, 4).unwrap()],
        protected: &[],
    };
    let image = Image::<Arm7TdmiThumb>::new(&code).prepare().unwrap();
    let entry = ImageEntry {
        point: AT,
        locations: &locations,
        inputs: &inputs,
    };
    let f = image
        .verify_guarded(AT, &locations, &inputs, &policy)
        .unwrap();
    let g = f.guarded();
    assert_eq!(g.flags_before(2), Some(0b101));
    assert_eq!(g.branch_taken(2), None);
    let cert = g.certificate();
    image.check_certificate(&entry, &cert, &policy).unwrap();
    let mapped = image.map_storage(&windows, &policy).unwrap();
    assert!(matches!(
        mapped.check_certificate(&entry, &cert),
        Err(CertificateError::Obligation(MappedError::Alias {
            input: 0,
            operand: 0,
            address: 0x103,
            alias: 1,
            target: StorageTarget::Image(ImagePart::Instruction(2))
        }))
    ));
    let mut pruned = cert.clone();
    pruned.states[3].clear();
    assert!(matches!(
        mapped.check_certificate(&entry, &pruned),
        Err(CertificateError::MissingSuccessor {
            input: 3,
            successor: 0
        })
    ));
    #[cfg(feature = "arm946e-s")]
    {
        use arm946e_s::{Arm946EsThumb, ThumbInstruction as T};
        let code = code.map(|(pc, op)| (pc, T::Armv4T(op)));
        let image = Image::<Arm946EsThumb>::new(&code).prepare().unwrap();
        let mapped = image.map_storage(&windows, &policy).unwrap();
        let v5 = mapped.verify_guarded(AT, &locations, &inputs).unwrap();
        let evidence = v5.guarded().certificate();
        assert_eq!(v5.guarded().flags_before(2), Some(1 << 2));
        assert_eq!(v5.guarded().branch_taken(2), Some(true));
        let start = ImageEntry {
            point: AT,
            locations: &locations,
            inputs: &inputs,
        };
        mapped.check_certificate(&start, &evidence).unwrap();
        // The Armv5TE invariant omits the clear-C outcome required on
        // ARM7TDMI. The assignment must be checked again on that profile.
        assert_eq!(
            evidence.check(&f, &policy),
            Err(CertificateError::MissingSuccessor {
                input: 1,
                successor: 3
            })
        );
    }
}
