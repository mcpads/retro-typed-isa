// ARM DDI 0100I A7.1.23, .27, .45 and .57. Derive both the raw
// selector and typed operands from the source register numbers.
use arm7tdmi::{
    LowRegister, Register, ThumbAluOperation, ThumbHighOperation, ThumbInstruction as I,
    ThumbRegisterList, decode_thumb_bytes, encode_thumb_bytes,
};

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
