// ARM DDI 0100I A7.1.23, .27, .45 and .57. Derive both the raw
// selector and typed operands from the source register numbers.
use arm7tdmi::{
    Arm7TdmiThumb, DecodeError, EncodeError, LowRegister, Register, ShiftKind, ThumbAluOperation,
    ThumbAssembler, ThumbAssemblerError, ThumbHighOperation, ThumbInstruction as I,
    ThumbRegisterList, decode_thumb_bytes, encode_thumb_bytes,
};
use typed_isa_core::TypedIsa;

fn check(word: u16, i: I, valid: bool) {
    let raw = word.to_le_bytes();
    assert_eq!(
        decode_thumb_bytes(&raw).ok(),
        valid.then_some(i),
        "{word:04x}"
    );
    assert_eq!(
        encode_thumb_bytes(&i).ok(),
        valid.then(|| raw.to_vec()),
        "{word:04x}"
    );
}

#[test]
fn multiply_takes_two_distinct_low_registers_before_v6() {
    for rd in 0..8 {
        for rm in 0..8 {
            check(
                0x4340 | rd | rm << 3,
                I::Alu {
                    operation: ThumbAluOperation::Multiply,
                    destination: LowRegister::new(rd as u8).unwrap(),
                    source: LowRegister::new(rm as u8).unwrap(),
                },
                rd != rm,
            );
        }
    }
}

// DDI 0406C.d A8.8.115 T1. Each field pair is recognized, but
// unpredictable before v6. A following BX LR cannot change that.
#[test]
fn thumb_square_is_an_operand_error_at_either_halfword_position() {
    for (pc, byte) in [(0, 0x40), (2, 0x6d), (4, 0x52)] {
        let raw = [byte, 0x43, 0x70, 0x47];
        let expected = DecodeError::UnpredictableEncoding {
            width: 16,
            value: 0x4300 + u32::from(byte),
        };
        assert_eq!(Arm7TdmiThumb::decode_one(&raw, &pc), Err(expected));
    }
}

#[test]
fn square_with_a_spare_low_register_uses_lsl_zero_then_mul() {
    // DDI 0100I A7.1.38. Copy r0 into a disposable r1. LSL #0
    // leaves V intact, unlike the ADD #0 form of a low-register copy.
    let r0 = LowRegister::new(0).unwrap();
    let r1 = LowRegister::new(1).unwrap();
    let mul = |source| I::Alu {
        operation: ThumbAluOperation::Multiply,
        destination: r0,
        source,
    };
    assert!(matches!(
        ThumbAssembler::new().emit(mul(r0)).assemble(0),
        Err(ThumbAssemblerError::Encode(
            EncodeError::InvalidOperand { .. }
        ))
    ));
    let program = ThumbAssembler::new()
        .emit(I::ShiftImmediate {
            kind: ShiftKind::LogicalLeft,
            destination: r1,
            source: r0,
            amount: 0,
        })
        .emit(mul(r1))
        .emit(I::BranchExchange {
            source: Register::LINK,
        })
        .assemble(0)
        .unwrap();
    assert_eq!(program.bytes(), [0x01, 0x00, 0x48, 0x43, 0x70, 0x47]);
}

#[test]
fn cmp_high_only_permits_pc_on_the_right() {
    for rn in 0..16 {
        for rm in 0..16 {
            check(
                0x4500 | (rn & 8) << 4 | rn & 7 | rm << 3,
                I::HighRegister {
                    operation: ThumbHighOperation::Compare,
                    destination: Register::new(rn as u8).unwrap(),
                    source: Register::new(rm as u8).unwrap(),
                },
                rn != 15 && (rn >= 8 || rm >= 8),
            );
        }
    }
}

#[test]
fn stm_base_value_must_be_defined_while_ldm_can_load_any_listed_base() {
    for base in 0..8 {
        for list in 1..=255u16 {
            for load in [false, true] {
                let listed = list & (1 << base) != 0;
                let lower = list & ((1 << base) - 1) != 0;
                check(
                    0xc000 | u16::from(load) << 11 | base << 8 | list,
                    I::MultipleTransfer {
                        load,
                        base: LowRegister::new(base as u8).unwrap(),
                        registers: ThumbRegisterList::new(list as u8).unwrap(),
                    },
                    load || !listed || !lower,
                );
            }
        }
    }
}
