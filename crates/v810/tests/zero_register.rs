// NEC V810 Family Architecture U10082E pp. 6, 58–61 and 65,
// Table 6-1 and §6.1. Only r0 is known. No other register is assumed zero.
use typed_isa_core::{
    AccessKind::Write,
    AccessOccurrence::{Always, Conditional},
    ControlAction as A, ControlBoundary as B, ControlTarget as T, StaticSemantics,
};
use v810::{ExceptionState, Location as L, PswField as P, SystemRegister as S, V810};

#[test]
fn zero_divisor_preserves_results_and_retries_the_faulting_instruction() {
    for (bytes, handler) in [
        ([0x60, 0x24, 0, 0], 0xffff_ff80),
        ([0x60, 0x2c, 0, 0], 0xffff_ff80),
        ([0x60, 0xf8, 0, 0x1c], 0xffff_ff60),
    ] {
        let pc = 0xffff_fffc;
        let (op, f) = V810::decode_with_semantics(&bytes, &pc).unwrap();
        assert_eq!(f.control_flow.fallthrough, None);
        assert!(
            matches!(f.control_flow.action,A::Boundary(B::Trap{target:Some(T::Direct(v)),resume:Some(r),..}) if (v,r)==(handler,pc))
        );
        for ep in [false, true] {
            for np in [false, true] {
                let f = V810::semantics_with_exception_state(
                    op.instruction(),
                    pc,
                    ExceptionState { ep, np },
                )
                .unwrap();
                let writes = |loc| {
                    f.location_accesses
                        .iter()
                        .find(|a| a.location == loc && a.kind == Write)
                        .map(|a| a.occurrence)
                };
                for (sr, when) in [
                    (S::Eipc, !ep),
                    (S::Eipsw, !ep),
                    (S::Fepc, ep),
                    (S::Fepsw, ep),
                    (S::Ecr, true),
                ] {
                    assert_eq!(
                        writes(L::SystemRegister(sr)),
                        (!np && when).then_some(Always)
                    );
                }
                assert!(!f.location_accesses.iter().any(|a| a.kind == Write
                    && matches!(
                        a.location,
                        L::Register(_) | L::Psw(P::Carry | P::Sign | P::Overflow | P::Zero)
                    )));
                if np {
                    assert!(matches!(f.control_flow.action, A::Boundary(B::Stop { .. })));
                } else {
                    let expected = if ep { 0xffff_ffd0 } else { handler };
                    assert!(
                        matches!(f.control_flow.action,A::Boundary(B::Trap{target:Some(T::Direct(v)),resume:Some(r),..}) if (v,r)==(expected,pc))
                    );
                }
            }
        }
        let mut unknown = bytes;
        unknown[0] |= 1;
        let (_, f) = V810::decode_with_semantics(&unknown, &pc).unwrap();
        assert!(matches!(f.control_flow.action, A::Continue));
    }
}

#[test]
fn floating_zero_divisor_has_one_vector_with_distinct_possible_causes() {
    for dst in [0, 1, 30, 31] {
        let (_, f) =
            V810::decode_with_semantics(&(0x1c00_f800u32 | (dst << 5)).to_le_bytes(), &0).unwrap();
        let status = |flag| {
            f.location_accesses
                .iter()
                .find(|a| a.location == L::Psw(flag) && a.kind == Write)
                .map(|a| a.occurrence)
        };
        assert_eq!(
            status(P::FloatingInvalidOperation),
            Some(if dst == 0 { Always } else { Conditional })
        );
        for flag in [P::FloatingReservedOperand, P::FloatingDivideByZero] {
            assert_eq!(status(flag), (dst != 0).then_some(Conditional));
        }
        for flag in [
            P::FloatingOverflow,
            P::FloatingUnderflow,
            P::FloatingPrecision,
        ] {
            assert_eq!(status(flag), None);
        }
    }
}
#[test]
fn jump_using_the_zero_register_has_a_known_target() {
    for r in 0u8..32 {
        let (_, f) = V810::decode_with_semantics(&[r, 0x18], &0x1000).unwrap();
        assert_eq!(
            f.control_flow.action.direct_transfer().map(|(p, _)| *p),
            (r == 0).then_some(0)
        );
    }
}
