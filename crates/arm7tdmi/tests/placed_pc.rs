//! ARM ARM DDI 0100I, BX in A4 and A7 and LDR in A4. Fixed source words
//! distinguish the stored program from the state at the destination.
use arm7tdmi::{
    AnalysisPoint as Point, Arm7TdmiArm as Arm, Arm7TdmiThumb as Thumb, DecodeError, EncodeError,
    Location, MemoryAddress, MemoryLocation, MemoryWidth, ProcessorMode::System, Reference,
    ThumbAssembler, decode_arm_bytes, decode_thumb_bytes, encode_thumb_bytes,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlTarget, ReferenceKind, StaticSemantics,
    TypedIsa,
};

#[test]
fn thumb_bx_pc_needs_a_word_boundary_even_though_its_encoding_is_a_halfword() {
    let bytes = 0x4778_u16.to_le_bytes();
    let op = decode_thumb_bytes(&bytes).unwrap();
    assert_eq!(encode_thumb_bytes(&op).unwrap(), bytes);
    for pc in [2, 0x0800_041e, 0xffff_fffe] {
        assert_eq!(
            Thumb::with_decoded(&bytes, &pc, |_, _| panic!("unaligned BX PC")).unwrap_err(),
            DecodeError::UnalignedAddress {
                location: pc,
                alignment: 4
            }
        );
        assert_eq!(
            Thumb::decode_one(&bytes, &pc).unwrap_err(),
            DecodeError::UnalignedAddress {
                location: pc,
                alignment: 4
            }
        );
        assert_eq!(
            Thumb::encode_one(&op, &pc).unwrap_err(),
            EncodeError::UnalignedAddress {
                location: pc,
                alignment: 4
            }
        );
        assert!(Thumb::semantics(&op, &Point::thumb(pc, System)).is_err());
        assert!(ThumbAssembler::new().emit(op).assemble(pc).is_err());
        // BX R0 can still be placed at either halfword.
        assert!(Thumb::decode_one(&0x4700_u16.to_le_bytes(), &pc).is_ok());
    }
    for pc in [0_u32, 0x0800_066c, 0xffff_fffc] {
        let decoded = Thumb::decode_one(&bytes, &pc).unwrap();
        let flow = Thumb::semantics(decoded.instruction(), &Point::thumb(pc, System))
            .unwrap()
            .control_flow;
        assert_eq!(
            flow.action,
            ControlAction::Transfer {
                target: ControlTarget::Direct(Point::arm(pc.wrapping_add(4), System))
            }
        );
        assert_eq!(flow.fallthrough, None);
    }
    let mut a = ThumbAssembler::new();
    a.emit(op).data([0, 0]);
    a.assemble(0x100).unwrap();
    // The next word cannot be declared as another Thumb instruction.
    a.emit(decode_thumb_bytes(&0x4700_u16.to_le_bytes()).unwrap());
    assert!(a.assemble(0x100).is_err());
}

#[test]
fn arm_bx_pc_uses_the_arm_pipeline_and_keeps_the_predicate() {
    for pc in [0x100_u32, 0xffff_fffc] {
        for word in [0xe12f_ff1f_u32, 0x112f_ff1f] {
            let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
            // DDI 0100I A2.7: a failed condition must not advance
            // sequentially from the final word to address zero.
            let result = Arm::semantics(&op, &Point::arm(pc, System));
            if pc == 0xffff_fffc && word >> 28 != 14 {
                assert!(result.is_err());
                continue;
            }
            let flow = result.unwrap().control_flow;
            assert_eq!(
                flow.action,
                ControlAction::Transfer {
                    target: ControlTarget::Direct(Point::arm(pc.wrapping_add(8), System))
                }
            );
            assert_eq!(
                flow.fallthrough,
                (word >> 28 != 14).then_some(Point::arm(pc.wrapping_add(4), System))
            );
        }
    }
}

#[test]
fn pc_relative_word_references_the_aligned_storage_even_when_rotated() {
    let at = Point::arm(0x0800_0408, System);
    let storage = Location::Memory(MemoryLocation {
        address: MemoryAddress::Literal(0x0800_0440),
        width: MemoryWidth::Known(4),
    });
    for low in 0..4_u32 {
        let op = decode_arm_bytes(&(0xe59f_0030 + low).to_le_bytes()).unwrap();
        assert_eq!(op.pc_relative_address(at.location), Some(0x0800_0440 + low));
        let facts = Arm::semantics(&op, &at).unwrap();
        assert!(
            facts
                .location_accesses
                .iter()
                .any(|a| a.kind == AccessKind::Read && a.location == storage)
        );
        let [r] = facts.static_references.as_slice() else {
            panic!()
        };
        assert_eq!(
            r.target,
            Reference::Memory {
                address: 0x0800_0440,
                byte_len: 4
            }
        );
        assert_eq!(r.occurrence, AccessOccurrence::Always);
        assert_eq!(r.kind, ReferenceKind::Read);
    }
}

#[test]
fn known_unpredictable_pc_load_address_has_no_committed_facts() {
    let at = Point::arm(0x100, System);
    // LDR pc with an unaligned word and LDRH with an odd address.
    for word in [0xe59f_f001_u32, 0xe51f_f002, 0xe1df_00b1] {
        let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
        assert!(Arm::semantics(&op, &at).is_err(), "{word:08x}");
        assert!(Arm::encode_one(&op, &at.location).is_err());
        assert!(Arm::decode_one(&word.to_le_bytes(), &at.location).is_err());
    }
}

#[test]
fn armv4t_ldr_pc_and_bx_use_distinct_state_rules() {
    let arm = Point::arm(0x0800_0670, System);
    let thumb = Point::thumb(0x0800_066c, System);
    for (bits, exchange, load) in [
        (
            0,
            Some(Point::arm(0x100, System)),
            Some(Point::arm(0x100, System)),
        ),
        (
            1,
            Some(Point::thumb(0x100, System)),
            Some(Point::arm(0x100, System)),
        ),
        (2, None, None),
        (
            3,
            Some(Point::thumb(0x102, System)),
            Some(Point::arm(0x100, System)),
        ),
    ] {
        let value = 0x100 + bits;
        assert_eq!(arm.exchange_target(value), exchange);
        assert_eq!(thumb.exchange_target(value), exchange);
        assert_eq!(arm.armv4t_ldr_pc_target(0x0800_0674, value), load);
        assert_eq!(thumb.armv4t_ldr_pc_target(0x0800_0674, value), None);
        assert_eq!(arm.armv4t_ldr_pc_target(0x0800_0675, value), None);
    }
}

#[test]
fn bytes_do_not_inherit_word_alignment_and_stores_use_the_physical_word() {
    let at = Point::arm(0x100, System);
    for (word, address, byte_len, kind) in [
        (0xe54f_0001_u32, 0x107, 1, ReferenceKind::Write),
        (0xe5df_0001, 0x109, 1, ReferenceKind::Read),
        (0xe1df_00d1, 0x109, 1, ReferenceKind::Read),
        (0xe50f_0001, 0x104, 4, ReferenceKind::Write),
        (0xe51f_0001, 0x104, 4, ReferenceKind::Read),
    ] {
        let op = decode_arm_bytes(&word.to_le_bytes()).unwrap();
        let facts = Arm::semantics(&op, &at).unwrap();
        assert_eq!(
            facts.static_references[0].target,
            Reference::Memory { address, byte_len }
        );
        assert_eq!(facts.static_references[0].kind, kind);
    }
}

// A7.1.17. A BL is one instruction even when only its first half fits.
#[test]
fn thumb_inline_checks_the_entire_pair_before_publishing_any_bytes() {
    use arm7tdmi::ThumbInstruction;
    use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};

    let instruction = ThumbInstruction::BranchLink { displacement: -4 };
    for available in 0..4 {
        let mut out = [0xa5; 5];
        assert_eq!(
            Thumb::encode_into(&instruction, &0, &mut out[..available]),
            Err(EncodeIntoError::BufferTooSmall {
                needed: 4,
                available
            })
        );
        assert_eq!(out, [0xa5; 5]);
    }
    let mut out = [0xa5; 5];
    let pc = 0xffff_fffe;
    assert!(matches!(
        Thumb::encode_into(&instruction, &pc, &mut out[..2]),
        Err(EncodeIntoError::Encode(EncodeError::InvalidOperand { .. }))
    ));
    assert_eq!(out, [0xa5; 5]);
    assert_eq!(
        Thumb::encode_unplaced_into(&instruction, &mut out)
            .unwrap()
            .get(),
        4
    );
    assert_eq!(out, [0xff, 0xf7, 0xfe, 0xff, 0xa5]);
    assert!(Thumb::with_encoded(&instruction, &pc, |_| panic!("pair crosses boundary")).is_err());

    let invalid = ThumbInstruction::BranchLink { displacement: 1 };
    assert!(matches!(
        Thumb::encode_unplaced_into(&invalid, &mut out[..0]),
        Err(EncodeIntoError::Encode(EncodeError::UnalignedField {
            value: 1,
            ..
        }))
    ));
    assert!(matches!(
        Thumb::encode_into(&invalid, &3, &mut out),
        Err(EncodeIntoError::Encode(EncodeError::UnalignedAddress {
            location: 3,
            alignment: 2
        }))
    ));
    assert_eq!(out, [0xff, 0xf7, 0xfe, 0xff, 0xa5]);
}
