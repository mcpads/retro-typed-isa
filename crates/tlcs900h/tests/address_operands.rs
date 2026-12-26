//! Toshiba TLCS-900/H CPU manual, pp. 43, 83, 85, 89 and 156–158.

use tlcs900h::{
    AnalysisPoint, EffectiveAddress, GeneralRegister, InstructionSemantics, Location,
    MemoryAddress, MemoryLocation, OperandSize, Reference, RegisterLocation, Tlcs900H,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, LocationAccess,
    ReferenceKind::{self, Address, Read, Write},
    StaticReference, StaticSemantics, StorageRelation, TypedIsa,
};

fn analyze(bytes: &[u8]) -> InstructionSemantics {
    let at = AnalysisPoint::new(0x12_0000);
    let decoded = Tlcs900H::decode_one(bytes, &at.location).unwrap();
    assert_eq!(decoded.source().as_slice(), bytes);
    Tlcs900H::semantics(decoded.instruction(), &at).unwrap()
}

#[test]
fn direct_byte_addresses_do_not_depend_on_the_code_bank() {
    // LDA and JP use the same address field for different purposes.
    for low in 0..=255 {
        let address = u32::from(low);
        let lda = analyze(&[0xf0, low, 0x34]);
        assert_eq!(
            lda.static_references,
            [StaticReference {
                target: Reference::Address(address),
                kind: Address,
                occurrence: AccessOccurrence::Always
            }]
        );
        let jp = analyze(&[0xf0, low, 0xd8]);
        assert_eq!(
            jp.control_flow.action,
            ControlAction::Transfer {
                target: ControlTarget::Direct(AnalysisPoint::new(address))
            }
        );
        assert!(jp.static_references.is_empty());
    }
}

#[test]
fn ordinary_index_extensions_read_only_the_encoded_parts_of_the_registers() {
    // CPU900H-43. Choose valid narrow indices that cannot name a long register.
    for (extension, index, width) in [(3, 5, OperandSize::Byte), (7, 6, OperandSize::Word)] {
        for (op, when) in [
            (0x34, AccessOccurrence::Always),
            (0xd7, AccessOccurrence::Conditional),
        ] {
            let facts = analyze(&[0xf3, extension, 0, index, op]); // LDA XIX or JP C
            let reads: Vec<_> = facts
                .location_accesses
                .into_iter()
                .filter(|a| {
                    a.kind == AccessKind::Read && matches!(a.location, Location::Register(_))
                })
                .collect();
            assert_eq!(reads.len(), 2);
            for (code, size) in [(0, OperandSize::Long), (index, width)] {
                let expected = LocationAccess {
                    location: Location::Register(RegisterLocation::Extended {
                        register: GeneralRegister::new(code).unwrap(),
                        size,
                    }),
                    kind: AccessKind::Read,
                    occurrence: when,
                };
                assert!(
                    reads.contains(&expected),
                    "missing {expected:?} in {reads:?}"
                );
            }
            assert!(facts.static_references.is_empty());
        }
    }
}

#[test]
fn direct_data_references_keep_both_endpoints_and_directions() {
    // CPU900H-83, -158. LD byte immediate, LD from a register, LD between
    // two direct operands, and INC of a direct byte.
    let operand = |address, byte_len, kind: ReferenceKind| StaticReference {
        target: Reference::Memory { address, byte_len },
        kind,
        occurrence: AccessOccurrence::Always,
    };
    for (bytes, expected) in [
        (&[0x08, 0x80, 0x11][..], vec![operand(0x80, 1, Write)]),
        (&[0xf0, 0xff, 0x50], vec![operand(0xff, 2, Write)]),
        (
            &[0xf2, 1, 0xcd, 0xab, 0x14, 0x34, 0x12],
            vec![operand(0x1234, 1, Read), operand(0xab_cd01, 1, Write)],
        ),
        (
            &[0xc0, 0x80, 0x61],
            vec![operand(0x80, 1, Read), operand(0x80, 1, Write)],
        ),
    ] {
        let actual = analyze(bytes).static_references;
        assert_eq!(actual.len(), expected.len(), "{bytes:02x?}");
        for access in expected {
            assert!(actual.contains(&access), "{bytes:02x?} missing {access:?}");
        }
    }
}

#[test]
fn address_encoding_width_does_not_change_the_underlying_bytes() {
    let memory = |address, byte_len| {
        Location::Memory(MemoryLocation {
            address: EffectiveAddress::Operand(address),
            byte_len,
        })
    };
    let byte = memory(MemoryAddress::Direct8(0x80), 1);
    for (other, expected) in [
        (
            memory(MemoryAddress::Direct16(0x80), 1),
            StorageRelation::Same,
        ),
        (
            memory(MemoryAddress::Direct24(0x7f), 2),
            StorageRelation::Overlapping,
        ),
        (
            memory(MemoryAddress::Direct16(0x81), 1),
            StorageRelation::Disjoint,
        ),
    ] {
        assert_eq!(Tlcs900H::storage_relation(&byte, &other), expected);
        assert_eq!(Tlcs900H::storage_relation(&other, &byte), expected);
    }
}
