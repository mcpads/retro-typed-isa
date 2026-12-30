//! PRM §§3.2 and 3.5.2 and Apps. C/D. Raw bytes are placed at CS:100h.
use super::*;
use program_analysis::memory::{Image, ImageEntry, StorageWindow};

#[test]
fn entry_parity_controls_an_alias_without_losing_the_other_flags() {
    let pf = L::Flag(Flag::Parity);
    // JP +6 / MOV FS:[40h],EAX / NOP. The store aliases the last NOP.
    let code = body::<C32>(&[&[0x7a, 6], &[0x64, 0xa3, 0x40, 0, 0, 0], &[0x90]]);
    let segs = map(Bits32);
    let image = Image::<C32>::new(&code).prepare_i386(segs).unwrap();
    let policy = Policy {
        writable: &[span(FS + 0x40, 4)],
        ..Policy::default()
    };
    let mapped = image
        .map_storage(
            &[
                StorageWindow {
                    logical: span(CS + 0x100, 9),
                    space: 7,
                    offset: 0,
                },
                StorageWindow {
                    logical: span(FS + 0x40, 4),
                    space: 7,
                    offset: 8,
                },
            ],
            &policy,
        )
        .unwrap();
    for (parity, mask) in [(None, u32::MAX), (Some(0), 0xffff), (Some(1), 0xffff_0000)] {
        let inputs = parity.map(|n| (pf, n));
        let entry = ImageEntry {
            point: at(Bits32),
            locations: &[pf],
            inputs: inputs.as_slice(),
        };
        let base = image
            .verify_guarded(entry.point, entry.locations, entry.inputs, &policy)
            .unwrap();
        let g = base.guarded();
        assert_eq!(g.assignments_before(0), Some(mask));
        assert_eq!(g.flags_before(0), Some(u16::MAX));
        assert_eq!(g.branch_taken(0), parity.map(|n| n == 1));
        let ok = parity == Some(1);
        let cert = g.certificate();
        image.check_certificate(&entry, &cert, &policy).unwrap();
        assert_eq!(
            mapped
                .verify_guarded(entry.point, entry.locations, entry.inputs)
                .is_ok(),
            ok
        );
        assert_eq!(mapped.check_certificate(&entry, &cert).is_ok(), ok);
        let mut missing = cert.clone();
        missing.states[0].pop().unwrap();
        assert!(
            segs.check_guarded_certificate(&base, &missing, &policy)
                .is_err()
        );
        let mut bad = cert;
        bad.states[0][0].flags = 32;
        assert!(
            segs.check_guarded_certificate(&base, &bad, &policy)
                .is_err()
        );
    }
    assert!(
        RegisterAnalysis::<C32>::analyze_with_inputs(&code, at(Bits32), &[pf], &[(pf, 2)]).is_err()
    );
}

#[test]
fn unselected_context_changes_still_invalidate_the_snapshot() {
    // CMP EAX,EAX / JZ +2 / MOV DS,AX / NOP
    let a = analyze::<C32>(
        &[&[0x39, 0xc0], &[0x74, 2], &[0x8e, 0xd8], &[0x90]],
        Bits16,
        &[],
    );
    let g = a.guarded();
    assert_eq!(g.branch_taken(1), Some(true));
    let map = map(Bits16);
    assert!(matches!(map.guarded_operands(&g, 1), Err(E::Unsupported)));
    assert_eq!(
        map.verify_guarded_memory(&g, &Policy::default()),
        Err(Violation::Missing { input: 2 })
    );
    assert!(
        map.check_guarded_certificate(&a, &g.certificate(), &Policy::default())
            .is_err()
    );
}

#[test]
fn no_implicit_linear_address_and_no_reuse_of_an_old_descriptor_limit() {
    // CLC / JC +3 / MOV [80h],AX / NOP
    let a = analyze::<C16>(
        &[&[0xf8], &[0x72, 3], &[0xa3, 0x80, 0], &[0x90]],
        Bits32,
        &[],
    );
    let g = a.guarded();
    let policy = Policy {
        writable: &[span(DS + 0x80, 2)],
        ..Policy::default()
    };
    let mut env = map(Bits32);
    let cert = g.certificate();
    assert!(g.verify_memory(&policy).is_err());
    assert!(cert.check(&a, &policy).is_err());
    env.check_guarded_certificate(&a, &cert, &policy).unwrap();
    env.ds.limit = 0x80;
    assert!(matches!(
        env.verify_guarded_memory(&g, &policy),
        Err(Violation::Operand {
            input: 2,
            reason: Reason::Address(E::Overflow),
            ..
        })
    ));
    assert!(env.check_guarded_certificate(&a, &cert, &policy).is_err());
    env.ds.limit = 0x81;
    env.ds.base = ES;
    assert!(env.check_guarded_certificate(&a, &cert, &policy).is_err());
}

#[test]
fn carry_chains_and_partial_writes() {
    // The key is 16*PF + 8*SF + 4*ZF + 2*CF + OF.
    for (start, carry, op, result, key) in [
        (0x127f, true, &[0x14, 0][..], 0x1280, 9), // ADC AL,0
        (0x12ff, true, &[0x14, 0], 0x1200, 22),
        (0x1200, true, &[0x1c, 0], 0x12ff, 26), // SBB AL,0
        (0x1280, true, &[0x1c, 0], 0x127f, 1),
        (0x127f, true, &[0xfe, 0xc0], 0x1280, 11), // INC AL retains CF
        (0x1200, false, &[0xfe, 0xc8], 0x12ff, 24), // DEC AL retains CF
        (0x1280, false, &[0xf6, 0xd8], 0x1280, 11), // NEG AL
        (0x12ff, false, &[0x34, 0xff], 0x1200, 20), // XOR AL,ff
        (0x100, false, &[0xa9, 0xff, 0xff, 0xff, 0xff], 0x100, 16), // TEST EAX,-1
        (0x8000_0000, false, &[0x83, 0xc0, 0xff], 0x7fff_ffff, 19), // ADD EAX,-1
    ] {
        let set = if carry { 0xf9 } else { 0xf8 };
        let a = analyze::<C32>(&[&[set], op, &[0x90]], Bits32, &[(D::Eax, start)]);
        let g = a.guarded();
        assert_eq!(g.values_after(1, &d(D::Eax)), Some(vec![result]), "{op:x?}");
        assert_eq!(g.assignments_before(2), Some(1u32 << key), "{op:x?}");
        g.certificate().check(&a, &Policy::default()).unwrap();
    }
}

#[test]
fn unspecified_flags_keep_both_outcomes_and_fixed_bits_still_prune() {
    // STC / TEST AL,1 / JB +1. The source is unknown. CF and OF clear.
    let logic = analyze::<C32>(
        &[&[0xf9], &[0xa8, 1], &[0x72, 1], &[0x90], &[0x90]],
        Bits32,
        &[],
    );
    let g = logic.guarded();
    assert_eq!(g.assignments_before(2), Some(0x1111_1111));
    assert_eq!(g.branch_taken(2), Some(false));
    // MOV AH,44h / SAHF / JP +1. OF remains unknown.
    let a = analyze::<C32>(
        &[&[0xb4, 0x44], &[0x9e], &[0x7a, 1], &[0x90], &[0x90]],
        Bits32,
        &[(D::Eax, 0)],
    );
    let g = a.guarded();
    assert_eq!(g.assignments_before(2), Some(3 << 20));
    assert_eq!(g.branch_taken(2), Some(true));
    // XOR EAX,EAX / MUL EBX / JP +1. PF is undefined after MUL.
    let a = analyze::<C32>(
        &[&[0x31, 0xc0], &[0xf7, 0xe3], &[0x7a, 1], &[0x90], &[0x90]],
        Bits32,
        &[],
    );
    assert_eq!(a.guarded().branch_taken(2), None);
    // LOOPE cannot take its edge with ZF clear, even for an unknown count.
    let a = analyze::<C32>(
        &[&[0x3c, 0], &[0xe1, 1], &[0x90], &[0x90]],
        Bits32,
        &[(D::Eax, 1)],
    );
    assert_eq!(a.guarded().branch_taken(1), Some(false));
}
