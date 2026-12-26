//! NEC U10082E, §5.1 and Tables 5-9 / 5-10. SETF (p. 90) explicitly
//! ignores imm5[4]. Bcond (p. 49) keeps an even disp9 for all conditions.
use typed_isa_core::{AccessKind, ControlAction, StaticSemantics, TypedIsa};
use v810::{InstructionForm, Location, PswField as Flag, V810};

#[test]
fn setf_ignores_bit_four_for_the_condition_and_keeps_it_for_encoding() {
    use Flag::{Carry as C, Overflow as V, Sign as S, Zero as Z};
    let conditions: [&[Flag]; 8] = [&[V], &[C], &[Z], &[C, Z], &[S], &[], &[S, V], &[Z, S, V]];
    for imm in 0..32u16 {
        let word = 0x4860 | imm; // SETF imm, r3
        let (decoded, facts) = V810::decode_with_semantics(&word.to_le_bytes(), &0x1000).unwrap();
        assert_eq!(decoded.instruction().form(), InstructionForm::SetFlag);
        assert_eq!(
            V810::encode_one(decoded.instruction(), &0x1000)
                .unwrap()
                .as_slice(),
            word.to_le_bytes()
        );
        let flags: Vec<_> = facts
            .location_accesses
            .iter()
            .filter_map(|a| match a.location {
                Location::Psw(flag) if a.kind == AccessKind::Read => Some(flag),
                _ => None,
            })
            .collect();
        let expected = conditions[(imm & 7) as usize];
        assert_eq!(flags.len(), expected.len());
        assert!(expected.iter().all(|flag| flags.contains(flag)));
    }
}

#[test]
fn condition_thirteen_never_branches_for_any_even_displacement() {
    for word in 0x9a00u16..=0x9bff {
        let source = word.to_le_bytes();
        let decoded = V810::decode_with_semantics(&source, &0x8000);
        if word & 1 != 0 {
            assert!(decoded.is_err());
            continue;
        }
        let (decoded, facts) = decoded.unwrap();
        assert_eq!(decoded.instruction().form(), InstructionForm::Nop);
        assert_eq!(
            V810::encode_one(decoded.instruction(), &0x8000)
                .unwrap()
                .as_slice(),
            source
        );
        assert_eq!(facts.control_flow.action, ControlAction::Continue);
        assert_eq!(facts.control_flow.fallthrough, Some(0x8002));
        assert!(facts.location_accesses.is_empty());
    }
}
