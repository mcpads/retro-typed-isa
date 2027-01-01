//! CPU900H-17/18, -43/44, -57, -85 and -166. Only condition 8
//! excludes a missed transfer. The manual does not place the address
//! update relative to the condition test. Keep the raw encoding valid.

use tlcs900h::{
    AnalysisPoint, Assembler, AssemblerError, Condition, GeneralRegister, Location, OperandSize,
    RegisterLocation, SemanticError, Tlcs900H, decode_bytes, encode_bytes,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    InlineEncode, SourceSemanticsError, StaticSemantics, TypedIsa, UnplacedEncode,
};

const AT: AnalysisPoint = AnalysisPoint::new(0x123400);

#[test]
fn only_an_unconditional_transfer_has_unambiguous_pointer_effects() {
    // Absolute bank, previous/current banks, XIX and XSP. The low
    // two bits of the selector supply the step independently of cc.
    for (prefix, selector) in [
        (0xf4, 0x00),
        (0xf5, 0xd2),
        (0xf4, 0xe0),
        (0xf5, 0xf1),
        (0xf4, 0xf1),
        (0xf5, 0xfd),
    ] {
        let pointer = Location::Register(RegisterLocation::Extended {
            register: GeneralRegister::new(selector & 0xfc).unwrap(),
            size: OperandSize::Long,
        });
        for family in [0xd0, 0xe0] {
            for cc in 0..16 {
                let raw = [prefix, selector, family | cc];
                let decoded = decode_bytes(&raw).unwrap();
                let op = decoded.instruction();
                assert_eq!(encode_bytes(op).unwrap(), raw);
                Tlcs900H::with_unplaced(op, |bytes| assert_eq!(bytes, raw)).unwrap();
                Tlcs900H::with_encoded(op, &AT.location, |bytes| assert_eq!(bytes, raw)).unwrap();
                assert_eq!(
                    Tlcs900H::encode_one(op, &AT.location).unwrap().as_slice(),
                    raw
                );
                let facts = Tlcs900H::decode_with_semantics(&raw, &AT);
                if cc != 8 {
                    assert!(
                        matches!(
                            facts,
                            Err(SourceSemanticsError::Semantics(
                                SemanticError::UnresolvedBranchUpdate { condition }
                            )) if condition as u8 == cc
                        ),
                        "{raw:02x?}"
                    );
                    continue;
                }
                let (_, facts) = facts.unwrap();
                assert_eq!(facts.control_flow.fallthrough, None);
                let updates: Vec<_> = facts
                    .location_accesses
                    .iter()
                    .filter(|a| a.location == pointer)
                    .map(|a| (a.kind, a.occurrence))
                    .collect();
                assert_eq!(updates.len(), 2, "{raw:02x?}");
                assert!(updates.contains(&(Read, Always)));
                assert!(updates.contains(&(Write, Always)));
                let stores: Vec<_> = facts
                    .location_accesses
                    .iter()
                    .filter_map(|a| match a.location {
                        Location::Memory(m) => Some((a.kind, a.occurrence, m.byte_len)),
                        _ => None,
                    })
                    .collect();
                if family == 0xe0 {
                    assert_eq!(stores, [(Write, Always, 4)]);
                } else {
                    assert!(stores.is_empty());
                }
            }
        }
    }
}

#[test]
fn checked_assembly_reports_the_missed_path_even_when_no_flags_are_needed() {
    for (bytes, condition) in [
        ([0xf5, 0xf1, 0xd0], Condition::False),
        ([0xf4, 0xf1, 0xe0], Condition::False),
        ([0xf4, 0xfd, 0xd7], Condition::Carry),
        ([0xf5, 0xe2, 0xef], Condition::NotCarry),
    ] {
        let ins = decode_bytes(&bytes).unwrap().into_instruction();
        let err = SemanticError::UnresolvedBranchUpdate { condition };
        assert_eq!(Tlcs900H::semantics(&ins, &AT), Err(err.clone()));
        assert!(matches!(
            Assembler::new().emit(ins).assemble(AT.location),
            Err(AssemblerError::Semantics(e)) if e == err
        ));
    }
}

#[test]
fn plain_targets_returns_and_nonbranch_updates_still_have_semantics() {
    for raw in [
        &[0xb4, 0xd0][..],
        &[0xb4, 0xe7],
        &[0xf3, 0xf0, 0xd7],
        &[0xb0, 0xf0],
        &[0xb0, 0xf7],
        &[0x60, 0],
        &[0xf4, 0xf1, 0x54],
        &[0xf5, 0xf2, 0x36],
        &[0xf5, 0xf1, 0xd8],
        &[0xf4, 0xf1, 0xe8],
    ] {
        let (decoded, _) = Tlcs900H::decode_with_semantics(raw, &AT).unwrap();
        Assembler::new()
            .emit(decoded.into_instruction())
            .assemble(AT.location)
            .unwrap();
    }
    // zz = 11 is an undefined encoding, before any question of effects.
    assert!(matches!(
        Tlcs900H::decode_with_semantics(&[0xf5, 0xf3, 0xd0], &AT),
        Err(SourceSemanticsError::Decode(_))
    ));
}
