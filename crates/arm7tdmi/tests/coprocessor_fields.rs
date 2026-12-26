// DDI 0100I A4.1.12, .19, .32, .36 and .96. A re-encoded
// neighbor can hide a value that leaked into a narrower field.
use arm7tdmi::{ArmInstruction::*, decode_arm_bytes, encode_arm_bytes};

fn decode(w: u32) -> arm7tdmi::ArmInstruction {
    let bytes = w.to_le_bytes();
    let op = decode_arm_bytes(&bytes).unwrap();
    assert_eq!(encode_arm_bytes(&op).unwrap(), bytes);
    op
}

#[test]
fn cdp_fields_do_not_include_bits_from_their_neighbors() {
    // CDP p2, #10, c5, c3, c4, #7
    let CoprocessorDataOperation {
        opcode,
        first,
        destination,
        coprocessor,
        info,
        second,
        ..
    } = decode(0xeea3_52e4)
    else {
        panic!()
    };
    assert_eq!(
        [
            opcode.value(),
            first.value(),
            destination.value(),
            coprocessor.value(),
            info,
            second.value()
        ],
        [10, 3, 5, 2, 7, 4]
    );
    for n in 0..16u32 {
        for (k, shift) in [20, 16, 12, 8, 0].into_iter().enumerate() {
            let w = (0xeeff_ffefu32 & !(15 << shift)) | (n << shift);
            let CoprocessorDataOperation {
                opcode,
                first,
                destination,
                coprocessor,
                second,
                ..
            } = decode(w)
            else {
                panic!()
            };
            let mut expected = [15; 5];
            expected[k] = n as u8;
            assert_eq!(
                [
                    opcode.value(),
                    first.value(),
                    destination.value(),
                    coprocessor.value(),
                    second.value()
                ],
                expected
            );
        }
    }
}

#[test]
fn transfer_fields_use_generic_four_bit_selectors() {
    for l in [0, 1 << 20] {
        let CoprocessorRegisterTransfer {
            first,
            coprocessor,
            second,
            ..
        } = decode(0xeea3_52f4 | l)
        else {
            panic!()
        };
        assert_eq!(
            [first.value(), coprocessor.value(), second.value()],
            [3, 2, 4]
        );
        let CoprocessorDataTransfer {
            coprocessor,
            register,
            ..
        } = decode(0xed83_52ff | l)
        else {
            panic!()
        };
        assert_eq!([coprocessor.value(), register.value()], [2, 5]);
    }
}
