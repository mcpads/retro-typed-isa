//! Table 5-4 of the W65C816S datasheet. Check every operand value,
//! including all 24 address bits. The four profile counts differ only
//! in the twelve immediates controlled by M and X.
use super::check;
use typed_isa_core::TypedIsa;
use w65c816::{
    AddressingMode as A, CodeLocation, Instruction, Operand as O, W65C816M8X8, W65C816M8X16,
    W65C816M16X8, W65C816M16X16,
};

#[path = "../../crates/w65c816/tests/fixtures/opcodes.rs"]
mod table;
use table::*;

fn values<P: TypedIsa<CodeLocation = CodeLocation, Instruction = Instruction>>(
    wide_m: bool,
    wide_x: bool,
) {
    let pc = CodeLocation::new(0x81, 0x8000);
    let mut counts = [0; 4];
    for (code, f) in (0u8..=255).zip(WDC_OPCODE_MATRIX) {
        let wide = (wide_m && ACCUMULATOR_IMMEDIATE_OPCODES.contains(&code))
            || (wide_x && INDEX_IMMEDIATE_OPCODES.contains(&code));
        let len = WDC_M8_X8_LENGTHS[code as usize] + usize::from(wide);
        counts[len - 1] += 1;
        let limit = 1u32 << (8 * (len - 1));
        for value in 0..limit {
            let [a, b, c, _] = value.to_le_bytes();
            let bytes = [code, a, b, c];
            let operand = match (f.mode, len) {
                (A::Relative8, 2) => O::Relative8(a as i8),
                (A::Relative16, 3) => O::Relative16(value as i16),
                (A::BlockMove, 3) => O::BlockMove {
                    destination_bank: a,
                    source_bank: b,
                },
                (_, 1) => O::None,
                (_, 2) => O::Byte(a),
                (_, 3) => O::Word(value as u16),
                (_, 4) => O::Long(value),
                _ => unreachable!(),
            };
            check::<P>(
                pc,
                &bytes[..len],
                Instruction::new(f.mnemonic, f.mode, operand),
            );
        }
    }
    let widened = 8 * u32::from(wide_m) + 4 * u32::from(wide_x);
    assert_eq!(counts, [50, 127 - widened, 61 + widened, 18]);
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn wdc_m8_x8() {
    values::<W65C816M8X8>(false, false);
}
#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn wdc_m8_x16() {
    values::<W65C816M8X16>(false, true);
}
#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn wdc_m16_x8() {
    values::<W65C816M16X8>(true, false);
}
#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn wdc_m16_x16() {
    values::<W65C816M16X16>(true, true);
}
