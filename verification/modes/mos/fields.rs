//! Negative products over the mnemonic, addressing and operand columns
//! of the three source tables. No fields are learned from a decoder.
use super::{hudson, nes, wdc};
use typed_isa_core::{StaticSemantics, TypedIsa};

fn distinct<T: Eq>(values: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut out = vec![];
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

#[test]
fn rp2a03_typed_product() {
    use rp2a03::{AddressingMode::*, Instruction, Operand as O};
    let modes = distinct(nes::SOURCE.map(|(_, f)| f.mode));
    let names = distinct(nes::SOURCE.map(|(_, f)| f.mnemonic));
    let legal = |mode| match mode {
        Implied | Accumulator => O::None,
        Relative => O::Relative(-53),
        Absolute | AbsoluteX | AbsoluteY | AbsoluteIndirect => O::Word(0x8137),
        _ => O::Byte(0xcb),
    };
    let operands = [O::None, O::Byte(0xcb), O::Relative(-53), O::Word(0x8137)];
    for (code, (_, f)) in (0..=u8::MAX).zip(nes::SOURCE) {
        for x in operands {
            let i = Instruction::from_opcode(code, x);
            assert_eq!(i.is_ok(), x == legal(f.mode), "{f:?} {x:?}");
        }
    }
    for name in &names {
        for &mode in &modes {
            // Prefer the documented spelling where present. Remaining
            // silicon aliases use the first selector in numeric order.
            let code = [true, false].into_iter().find_map(|doc| {
                nes::SOURCE
                    .iter()
                    .position(|&(d, f)| d == doc && f.mnemonic == *name && f.mode == mode)
            });
            for x in operands {
                let actual = Instruction::new(*name, mode, x)
                    .ok()
                    .map(|i| usize::from(i.opcode()));
                assert_eq!(
                    actual,
                    code.filter(|_| x == legal(mode)),
                    "{name:?} {mode:?} {x:?}"
                );
            }
        }
    }
    assert_eq!((names.len(), modes.len()), (75, 13));
}

#[test]
fn hudson_typed_product() {
    use huc6280::{AddressingMode::*, Instruction, Mnemonic::*, Operand as O};
    let forms = hudson::MANUAL.into_iter().flatten().map(|(_, f)| f);
    let modes = distinct(forms.clone().map(|f| f.mode));
    let names = distinct(forms.map(|f| f.mnemonic));
    let ops = [
        O::None,
        O::Byte(0x3c),
        O::Relative(-61),
        O::Word(0xad51),
        O::ImmediateZeroPage {
            immediate: 0x3c,
            address: 0x51,
        },
        O::ImmediateAbsolute {
            immediate: 0x3c,
            address: 0xad51,
        },
        O::ZeroPageRelative {
            address: 0x51,
            displacement: -61,
        },
        O::BlockTransfer {
            source: 0xad51,
            destination: 0x9124,
            length: 0x1234,
        },
    ];
    let legal = |mode| match mode {
        Implied | Accumulator => ops[0],
        Relative => ops[2],
        Absolute | AbsoluteX | AbsoluteY | AbsoluteIndirect | AbsoluteIndexedIndirectX => ops[3],
        ImmediateZeroPage | ImmediateZeroPageX => ops[4],
        ImmediateAbsolute | ImmediateAbsoluteX => ops[5],
        ZeroPageRelative => ops[6],
        BlockTransfer => ops[7],
        _ => ops[1],
    };
    for (code, row) in (0..=u8::MAX).zip(hudson::MANUAL) {
        for x in ops {
            let i = Instruction::from_opcode(code, x);
            assert_eq!(
                i.is_ok(),
                row.is_some_and(|(_, f)| x == legal(f.mode)),
                "{code:02x} {x:?}"
            );
        }
    }
    for &name in &names {
        for &mode in &modes {
            let code = hudson::MANUAL
                .iter()
                .position(|row| row.is_some_and(|(_, f)| f.mnemonic == name && f.mode == mode));
            for x in ops {
                let i = Instruction::new(name, mode, x)
                    .ok()
                    .map(|i| usize::from(i.opcode()));
                assert_eq!(
                    i,
                    code.filter(|_| x == legal(mode)),
                    "{name:?} {mode:?} {x:?}"
                );
            }
        }
    }
    for bit in 8..=255 {
        for name in [Rmb { bit }, Smb { bit }, Bbr { bit }, Bbs { bit }] {
            for &mode in &modes {
                assert!(
                    Instruction::new(name, mode, legal(mode)).is_err(),
                    "{name:?} {mode:?}"
                );
            }
        }
    }
    assert_eq!((names.len(), modes.len()), (117, 21));
}

fn wdc_product<P>(mode: w65c816::CpuMode, m16: bool, x16: bool)
where
    P: w65c816::W65C816Profile
        + TypedIsa<CodeLocation = w65c816::CodeLocation>
        + StaticSemantics<AnalysisPoint = w65c816::AnalysisPoint>,
{
    use w65c816::{AddressingMode as A, AnalysisPoint, CodeLocation, Instruction, Operand as O};
    let pc = CodeLocation::new(0x81, 0x8000);
    let at = AnalysisPoint::new(pc, mode);
    let modes = distinct(wdc::WDC_OPCODE_MATRIX.map(|f| f.mode));
    let names = distinct(wdc::WDC_OPCODE_MATRIX.map(|f| f.mnemonic));
    let variants = [
        O::None,
        O::Byte(0xe3),
        O::Word(0xa123),
        O::Long(0x812345),
        O::Relative8(-32),
        O::Relative16(-1234),
        O::BlockMove {
            destination_bank: 0xa7,
            source_bank: 0x31,
        },
        O::Long(0x1000000),
    ];
    for &name in &names {
        for &addressing in &modes {
            let row = wdc::WDC_OPCODE_MATRIX
                .iter()
                .position(|f| f.mnemonic == name && f.mode == addressing);
            let valid = row.map(|n| match addressing {
                A::Relative8 => 4,
                A::Relative16 => 5,
                A::BlockMove => 6,
                _ if (m16 && wdc::ACCUMULATOR_IMMEDIATE_OPCODES.contains(&(n as u8)))
                    || (x16 && wdc::INDEX_IMMEDIATE_OPCODES.contains(&(n as u8))) =>
                {
                    2
                }
                _ => wdc::WDC_M8_X8_LENGTHS[n] - 1,
            });
            for (tag, x) in variants.iter().enumerate() {
                let i = Instruction::new(name, addressing, x.clone());
                let ok = valid == Some(tag);
                let form = P::form(&i).ok();
                assert_eq!(
                    form,
                    row.filter(|_| ok).map(|n| wdc::WDC_OPCODE_MATRIX[n]),
                    "{mode:?} {i:?}"
                );
                let bytes = P::encode_one(&i, &pc).ok();
                assert_eq!(
                    bytes.map(|b| b.as_slice()[0] as usize),
                    row.filter(|_| ok),
                    "{mode:?} {i:?}"
                );
                assert_eq!(P::semantics(&i, &at).is_ok(), ok, "{mode:?} {i:?}");
            }
        }
    }
    assert_eq!((names.len(), modes.len()), (92, 25));
}

#[test]
fn wdc_operand_tags_and_execution_modes() {
    use w65c816::*;
    wdc_product::<W65C816M8X8>(CpuMode::Emulation, false, false);
    wdc_product::<W65C816M8X8>(CpuMode::NATIVE_M8_X8, false, false);
    wdc_product::<W65C816M8X16>(CpuMode::NATIVE_M8_X16, false, true);
    wdc_product::<W65C816M16X8>(CpuMode::NATIVE_M16_X8, true, false);
    wdc_product::<W65C816M16X16>(CpuMode::NATIVE_M16_X16, true, true);
}
