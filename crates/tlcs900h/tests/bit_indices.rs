//! CPU900H-41, -53, -54, -60, -92, -117, -126, -140, -145,
//! -150, -154 and the bit table on p. 163. The #4 field outlives the
//! register width. The STCF note gives the unchanged-byte case explicitly.
use tlcs900h::{
    AnalysisPoint, Assembler,
    BitOperation::*,
    CurrentRegister, GeneralRegister, Instruction as I, Location,
    OperandSize::{Byte, Word},
    RegisterEncoding::{Current, Extended},
    RegisterInstruction as R, RegisterOperation, Tlcs900H, decode_bytes, encode_bytes,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    ReferenceKind, StaticSemantics,
};

#[test]
fn a_four_bit_field_is_not_a_guarantee_of_a_bit_in_a_byte() {
    let mut unsupported = 0;
    let mut writes = 0;
    let mut assembly = 0;
    let mut count = 0;
    for (size, compact, extended) in [(Byte, 0xc8, 0xc7), (Word, 0xd8, 0xd7)] {
        for r in 0..8u8 {
            for (register, mut bytes) in [
                (Current(CurrentRegister::new(r).unwrap()), vec![compact + r]),
                (
                    Extended(GeneralRegister::new(0x20 + 2 * r).unwrap()),
                    vec![extended, 0x20 + 2 * r],
                ),
            ] {
                let length = bytes.len();
                for (op, operation) in [
                    (0x20, AndCarry),
                    (0x21, OrCarry),
                    (0x22, XorCarry),
                    (0x23, LoadCarry),
                    (0x24, StoreCarry),
                    (0x30, Reset),
                    (0x31, Set),
                    (0x32, Change),
                    (0x33, Test),
                    (0x34, TestAndSet),
                ] {
                    for bit in 0..16 {
                        bytes.truncate(length);
                        bytes.extend([op, bit]);
                        count += 1;
                        let i = I::Register(RegisterOperation {
                            size,
                            register,
                            instruction: if op < 0x30 {
                                R::CarryImmediate { operation, bit }
                            } else {
                                R::BitImmediate { operation, bit }
                            },
                        });
                        assert_eq!(encode_bytes(&i).unwrap(), bytes);
                        assert_eq!(decode_bytes(&bytes).unwrap().into_instruction(), i);
                        let f = Tlcs900H::semantics(&i, &AnalysisPoint::new(0));
                        // 8..15 cannot name a bit of a byte. Keep an encoding
                        // with no specified result out of checked code. STCF
                        // explicitly leaves the destination unchanged.
                        let in_range = size == Word || bit < 8;
                        let available = in_range || operation == StoreCarry;
                        unsupported += usize::from(f.is_ok() != available);
                        let mut a = Assembler::new();
                        a.emit(i);
                        assembly += usize::from(a.assemble(0).is_ok() != available);
                        if let Ok(f) = f
                            && operation == StoreCarry
                        {
                            let updates: Vec<_> = f
                                .location_accesses
                                .iter()
                                .filter(|a| a.kind == Write)
                                .collect();
                            let correct = if in_range {
                                matches!(updates.as_slice(),[u] if matches!(u.location,Location::Register(_)) && u.occurrence==Always)
                            } else {
                                updates.is_empty()
                            };
                            writes += usize::from(!correct);
                        }
                    }
                }
            }
        }
    }
    assert_eq!(count, 2 * 16 * 10 * 16);
    assert_eq!(
        (unsupported, assembly, writes),
        (0, 0, 0),
        "semantics, assembly, STCF writes"
    );
}

#[test]
fn accumulator_stcf_may_leave_a_byte_unchanged() {
    for (raw, expected) in [
        (&[0xcb, 0x2c][..], Conditional),
        (&[0xdb, 0x2c], Always),
        (&[0xc7, 0x13, 0x2c], Conditional),
        (&[0xd7, 0x12, 0x2c], Always),
        (&[0xb6, 0x2c], Conditional),
        (&[0xf1, 0x10, 0x08, 0x2c], Conditional),
        (&[0xf1, 0x10, 0x08, 0xa7], Always),
    ] {
        let (_, facts) = Tlcs900H::decode_with_semantics(raw, &AnalysisPoint::new(0)).unwrap();
        for access in &facts.location_accesses {
            if access.kind == Read
                && (access.location == Location::CarryFlag
                    || matches!(access.location, Location::Memory(_)))
            {
                assert_eq!(access.occurrence, expected, "{raw:02x?}");
            }
        }
        let writes: Vec<_> = facts
            .location_accesses
            .iter()
            .filter(|a| a.kind == Write)
            .collect();
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].occurrence, expected, "{raw:02x?}");
        if raw[0] == 0xf1 {
            assert!(
                facts
                    .static_references
                    .iter()
                    .any(|r| r.kind == ReferenceKind::Write && r.occurrence == expected)
            );
        }
    }
}

#[test]
fn stcf_to_a_always_uses_the_selector_but_not_always_the_carry() {
    for at in [
        AnalysisPoint::new(0),
        AnalysisPoint::with_current_bank(0, 2),
    ] {
        for raw in [&[0xc9, 0x2c][..], &[0xc7, 0xe0, 0x2c]] {
            let (_, f) = Tlcs900H::decode_with_semantics(raw, &at).unwrap();
            let mut reads = f.location_accesses.iter().filter(|a| a.kind == Read);
            let a = reads.find(|a| a.location != Location::CarryFlag).unwrap();
            assert_eq!(a.occurrence, Always);
            let data = f
                .location_accesses
                .iter()
                .find(|a| a.kind == Write)
                .unwrap();
            assert_eq!(data.occurrence, Conditional);
            assert_eq!(
                Tlcs900H::storage_relation(&a.location, &data.location),
                typed_isa_core::StorageRelation::Same
            );
            assert_eq!(f.location_accesses.len(), 3);
        }
    }
}
