// Hudson Software Manual tables 2-3-1 through 2-3-3 and the individual
// flag effects of CMP, TAM, SET and the relative branches.
use huc6280::{
    AnalysisPoint, HuC6280,
    Location::{self, MemoryPageRegister as Mpr, Register, Status},
    RegisterLocation::*,
    StatusLocation::*,
    TState, decode_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::ScratchError,
    memory::{CertificateError, Policy},
};

fn analyze(bytes: &[u8], t: TState) -> RegisterAnalysis<HuC6280> {
    let mut code = Vec::new();
    let mut off = 0;
    while off < bytes.len() {
        let ins = decode_bytes(&bytes[off..]).unwrap();
        code.push((0x8000 + off as u16, ins));
        off += ins.encoded_len();
    }
    RegisterAnalysis::analyze(
        &code,
        AnalysisPoint::new(0x8000, t),
        &[
            Register(Accumulator),
            Register(X),
            Register(Y),
            Mpr(2),
            Status(Negative),
            Status(Zero),
            Status(Carry),
            Status(Overflow),
        ],
    )
    .unwrap()
}

const EMPTY: Policy<'_> = Policy {
    readable: &[],
    writable: &[],
    protected: &[],
};

#[test]
fn subtraction_keeps_v_and_uses_no_borrow_for_carry() {
    // Load #$01, clear V, set C, compare with #$ff. The mathematical
    // difference -254 gives an 8-bit value of 2, borrow and N=Z=V=0.
    for (load, compare) in [(0xa9, 0xc9), (0xa2, 0xe0), (0xa0, 0xc0)] {
        for (branch, expected) in [
            (0x10, true),
            (0x30, false),
            (0x50, true),
            (0x70, false),
            (0x90, true),
            (0xb0, false),
            (0xd0, true),
            (0xf0, false),
        ] {
            let base = analyze(
                &[
                    load, 1, 0xb8, 0x38, compare, 255, branch, 3, 0x8d, 0, 0x40, 0xea,
                ],
                TState::Clear,
            );
            let guarded = base.guarded();
            assert_eq!(base.branch_taken(4), Some(expected));
            assert_eq!(guarded.branch_taken(4), Some(expected));
            assert_eq!(guarded.flags_before(4), Some(1));
            assert_eq!(guarded.verify_memory(&EMPTY).is_ok(), expected);
            assert_eq!(guarded.certificate().check(&base, &EMPTY).is_ok(), expected);
        }
    }
}

#[test]
fn same_flag_views_survive_mapper_updates_and_swap() {
    // LDA #$80 / TAM #$04 / CLA / SAX / TMA #$04 / BMI outside.
    // Clearing A does not set Z. TAM, TMA and SAX leave N and Z alone.
    let a = analyze(
        &[
            0xa9, 128, 0x53, 4, 0x62, 0x22, 0x43, 4, 0x30, 3, 0x8d, 0, 0x40,
        ],
        TState::Clear,
    );
    let g = a.guarded();
    assert_eq!(g.flags_before(5), Some(0x0f00));
    assert_eq!(g.values_before(5, &Register(Accumulator)), Some(vec![128]));
    assert_eq!(g.values_before(5, &Mpr(2)), Some(vec![128]));
    assert_eq!(g.branch_taken(5), Some(true));
    assert!(!g.reachable(6));
    let mut cert = g.certificate();
    cert.check(&a, &EMPTY).unwrap();
    cert.states[5][0].values[3] = Some(vec![256]);
    assert!(matches!(
        cert.check(&a, &EMPTY),
        Err(CertificateError::InvalidState { input: 5, .. })
    ));
}

#[test]
fn a_t_selected_result_is_not_the_accumulator() {
    // LDX #0 / LDA #$80 / SET or NOP / EOR #$80 / BEQ outside.
    // T selects memory at $2000. Its data and resulting zero bit are unknown.
    for (op, expected) in [(0xf4, None), (0xea, Some(true))] {
        let a = analyze(
            &[0xa2, 0, 0xa9, 128, op, 0x49, 128, 0xf0, 3, 0x8d, 0, 0x40],
            TState::Clear,
        );
        let g = a.guarded();
        assert_eq!(g.branch_taken(4), expected);
        let zp = [ByteSpan::new(0x2000, 1).unwrap()];
        let policy = Policy {
            readable: &zp,
            writable: &zp,
            protected: &[],
        };
        assert_eq!(g.certificate().check(&a, &policy).is_ok(), op == 0xea);
    }
}

#[test]
fn memory_bit_branches_never_use_nzcv_as_a_substitute() {
    for op in [0x0f, 0x8f] {
        let a = analyze(&[0x18, op, 1, 3, 0x8d, 0, 0x40], TState::Clear);
        let g = a.guarded();
        assert_eq!(g.branch_taken(1), None);
        assert!(g.reachable(2));
        let policy = Policy {
            readable: &[ByteSpan::new(0x2001, 1).unwrap()],
            ..EMPTY
        };
        assert!(g.verify_memory(&policy).is_err());
    }
}

#[test]
fn php_after_set_does_not_consume_the_pending_t_as_stack_data() {
    // Hudson H8-5. PHP pushes the incoming carry but fixed B and T.
    // ADC instead uses T to select its accumulator.
    let push = analyze(&[0xf4, 0x08], TState::Clear);
    let add = analyze(&[0xf4, 0x69, 1], TState::Clear);
    for bit in [Break, MemoryOperation] {
        assert!(!push.graph().live_in(&Status(bit), |_| false)[1]);
    }
    assert!(push.graph().live_in(&Status(Carry), |_| false)[1]);
    assert!(add.graph().live_in(&Status(MemoryOperation), |_| false)[1]);
}

#[test]
fn insertion_cannot_consume_a_pending_set_or_switch_the_page() {
    let check = |t, bytes: &[u8], outputs: &[Location]| {
        analyze(&[0xea], t).verify_scratch_before(
            0,
            &[decode_bytes(bytes).unwrap()],
            outputs,
            |_, _| false,
        )
    };
    assert!(check(TState::Clear, &[0xa9, 1], &[]).is_ok());
    let t = &[Status(MemoryOperation)];
    for state in [TState::Set, TState::Unknown] {
        assert!(matches!(
            check(state, &[0xea], t),
            Err(ScratchError::Unsupported(..))
        ));
    }
    assert!(matches!(
        check(TState::Clear, &[0xf4], t),
        Err(ScratchError::Unsupported(..))
    ));
    assert!(matches!(
        check(TState::Clear, &[0x53, 4], &[Mpr(2)]),
        Err(ScratchError::Unsupported(..))
    ));
}
