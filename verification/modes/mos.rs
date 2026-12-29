//! Share only the source tables with the crate tests. The counts are
//! by physical selector, so distinct NMOS aliases stay distinct.
use super::{check, reject, unencodable};
use typed_isa_core::TypedIsa;

#[path = "../../crates/huc6280/tests/fixtures/opcodes.rs"]
mod hudson;
#[path = "../../crates/rp2a03/tests/fixtures/opcodes.rs"]
mod nes;
#[path = "../../crates/w65c816/tests/fixtures/opcodes.rs"]
mod wdc;

#[test]
pub(crate) fn rp2a03_physical_selectors_and_operands() {
    use rp2a03::{AddressingMode::*, Instruction, Operand as O, Rp2A03};
    let mut sizes = [0; 3];
    for (code, (documented, f)) in (0u8..=255).zip(nes::SOURCE) {
        let len = match f.mode {
            Implied | Accumulator => 1,
            Immediate
            | ZeroPage
            | ZeroPageX
            | ZeroPageY
            | ZeroPageIndexedIndirectX
            | ZeroPageIndirectIndexedY
            | Relative => 2,
            Absolute | AbsoluteX | AbsoluteY | AbsoluteIndirect => 3,
        };
        sizes[len - 1] += 1;
        for n in 0..len {
            reject::<Rp2A03>(0x8000, &[code, 0x35][..n]);
        }
        for v in 0..1u32 << (8 * (len - 1)) {
            let [a, b, _, _] = v.to_le_bytes();
            let operand = match (f.mode, len) {
                (Relative, _) => O::Relative(a as i8),
                (_, 1) => O::None,
                (_, 2) => O::Byte(a),
                _ => O::Word(v as u16),
            };
            let i = if documented {
                Instruction::new(f.mnemonic, f.mode, operand).unwrap()
            } else {
                Instruction::from_opcode(code, operand).unwrap()
            };
            check::<Rp2A03>(0x8000, &[code, a, b][..len], i);
            assert_eq!((i.form(), i.operand(), i.opcode()), (f, operand, code));
        }
    }
    assert_eq!(sizes, [47, 128, 81]);
}

#[test]
fn huc6280_addresses_bits_and_test_masks() {
    use huc6280::{AddressingMode::*, HuC6280, Instruction, Operand as O};
    let mut sizes = [0; 8];
    for (code, row) in (0u8..=255).zip(hudson::MANUAL) {
        let buf = [code, 0xac, 0x23, 0x45, 0x29, 0xec, 0x43];
        let Some((_, f)) = row else {
            sizes[0] += 1;
            reject::<HuC6280>(0x8000, &buf);
            continue;
        };
        let len = match f.mode {
            Implied | Accumulator => 1,
            Immediate
            | ZeroPage
            | ZeroPageX
            | ZeroPageY
            | ZeroPageIndexedIndirectX
            | ZeroPageIndirectIndexedY
            | ZeroPageIndirect
            | Relative => 2,
            Absolute
            | AbsoluteX
            | AbsoluteY
            | AbsoluteIndirect
            | AbsoluteIndexedIndirectX
            | ZeroPageRelative
            | ImmediateZeroPage
            | ImmediateZeroPageX => 3,
            ImmediateAbsolute | ImmediateAbsoluteX => 4,
            BlockTransfer => 7,
        };
        sizes[len] += 1;
        for n in 0..len {
            reject::<HuC6280>(0x8000, &buf[..n]);
        }
        if len == 7 {
            continue;
        } // All three words are symbolic in Kani.
        for v in 0..1u32 << (8 * (len - 1)) {
            let [a, b, c, _] = v.to_le_bytes();
            let operand = match (f.mode, len) {
                (Relative, _) => O::Relative(a as i8),
                (ZeroPageRelative, _) => O::ZeroPageRelative {
                    address: a,
                    displacement: b as i8,
                },
                (ImmediateZeroPage | ImmediateZeroPageX, _) => O::ImmediateZeroPage {
                    immediate: a,
                    address: b,
                },
                (ImmediateAbsolute | ImmediateAbsoluteX, _) => O::ImmediateAbsolute {
                    immediate: a,
                    address: (v >> 8) as u16,
                },
                (_, 1) => O::None,
                (_, 2) => O::Byte(a),
                (_, 3) => O::Word(v as u16),
                _ => unreachable!(),
            };
            let i = Instruction::new(f.mnemonic, f.mode, operand).unwrap();
            check::<HuC6280>(0x8000, &[code, a, b, c][..len], i);
            assert_eq!((i.form(), i.operand(), i.opcode()), (f, operand, code));
        }
    }
    assert_eq!(sizes, [22, 44, 111, 72, 2, 0, 0, 5]);
}

// Table 5-4. A following byte always belongs to the next instruction
// in narrow mode, even if a wider interpretation is also well-formed.
fn widths<P>(m16: bool, x16: bool)
where
    P: TypedIsa<CodeLocation = w65c816::CodeLocation, Instruction = w65c816::Instruction>,
{
    use w65c816::{CodeLocation, Instruction, Operand};
    let pc = CodeLocation::new(0x81, 0x8000);
    for (code, f) in (0u8..=255).zip(wdc::WDC_OPCODE_MATRIX) {
        let m = wdc::ACCUMULATOR_IMMEDIATE_OPCODES.contains(&code);
        let x = wdc::INDEX_IMMEDIATE_OPCODES.contains(&code);
        let wide = (m && m16) || (x && x16);
        let len = wdc::WDC_M8_X8_LENGTHS[code as usize] + usize::from(wide);
        let op = |value| Instruction::new(f.mnemonic, f.mode, value);
        for n in 0..len {
            reject::<P>(pc, &[code, 0x33, 0x5e][..n]);
        }
        if len == 4 {
            for bank in 0u8..=255 {
                let address = (u32::from(bank) << 16) | 0x3195;
                check::<P>(pc, &[code, 0x95, 0x31, bank], op(Operand::Long(address)));
            }
            for bad in [0x0100_0000, u32::MAX] {
                unencodable::<P>(pc, op(Operand::Long(bad)));
            }
        }
        if !m && !x {
            continue;
        }
        for n in 0..=u16::MAX {
            let [lo, hi] = n.to_le_bytes();
            let wire = [code, lo, hi];
            let small = op(Operand::Byte(lo));
            let large = op(Operand::Word(n));
            if wide {
                check::<P>(pc, &wire, large);
                unencodable::<P>(pc, small);
            } else {
                let actual = P::decode_one(&wire, &pc).unwrap();
                assert_eq!(actual.instruction(), &small);
                assert_eq!(actual.source().as_slice(), &wire[..2]);
                check::<P>(pc, &wire[..2], small);
                unencodable::<P>(pc, large);
            }
        }
    }
}

#[test]
pub(crate) fn wdc_immediate_extent_and_bank_fields() {
    widths::<w65c816::W65C816M8X8>(false, false);
    widths::<w65c816::W65C816M8X16>(false, true);
    widths::<w65c816::W65C816M16X8>(true, false);
    widths::<w65c816::W65C816M16X16>(true, true);
}
mod fields;
mod hudson_state;

mod wdc_state;
