//! ARM DDI 0100I A5.2, A7 and the ARM7TDMI Thumb instruction formats
//! 6–11 and 14–15. Identify memory selectors from the raw formats.
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiThumb, Location, ProcessorMode::Irq, Register, decode_arm_bytes,
    decode_thumb_bytes,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{Operand, arm7},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
};

#[test]
fn every_thumb_memory_selector_preserves_the_direction_and_byte_range() {
    let at = AnalysisPoint::thumb(0x8102, Irq);
    let sp = 0x4000;
    let low = |r: u32| 0x100 * ((r & 7) + 1);
    let reg = |r| Location::Register(at.register_location(Register::new(r).unwrap()));
    let mut inputs = (0..8)
        .map(|n| (reg(n), low(u32::from(n))))
        .collect::<Vec<_>>();
    inputs.push((reg(13), sp));
    let regs = inputs.iter().map(|&(r, _)| r).collect::<Vec<_>>();
    let mut total = 0;
    let mut unpredictable_stores = 0;
    for bits in 0u32..=65535 {
        let load = bits & 0x800 != 0;
        let immediate = (bits >> 6) & 31;
        let base = low(bits >> 3);
        let (read, start, n) = match bits {
            0x4800..=0x4fff => (true, 0x8104 + 4 * (bits & 255), 4),
            0x5000..=0x5fff => {
                let op = (bits >> 9) & 7;
                let size = [4, 2, 1, 1, 4, 2, 1, 2][op as usize];
                (op >= 3, base + low(bits >> 6), size)
            }
            0x6000..=0x6fff => (load, base + immediate * 4, 4),
            0x7000..=0x7fff => (load, base + immediate, 1),
            0x8000..=0x8fff => (load, base + immediate * 2, 2),
            0x9000..=0x9fff => (load, sp + 4 * (bits & 255), 4),
            0xb401..=0xb5ff | 0xbc01..=0xbdff => {
                let width = 4 * (bits & 511).count_ones();
                (load, if load { sp } else { sp - width }, width)
            }
            0xc000..=0xcfff if bits & 255 != 0 => {
                // A7.1.57: if a stored base is not first in the list,
                // its stored value is unpredictable. Account for those
                // selectors explicitly alongside the defined transfers.
                let rn = (bits >> 8) & 7;
                let list = bits & 255;
                if !load && list & (1 << rn) != 0 && list.trailing_zeros() < rn {
                    assert!(matches!(
                        decode_thumb_bytes(&(bits as u16).to_le_bytes()),
                        Err(arm7tdmi::DecodeError::UnpredictableEncoding { .. })
                    ));
                    #[cfg(feature = "arm946e-s")]
                    assert!(arm946e_s::decode_thumb_bytes(&(bits as u16).to_le_bytes()).is_err());
                    unpredictable_stores += 1;
                    continue;
                }
                (load, low(rn), 4 * list.count_ones())
            }
            _ => continue,
        };
        let check = |ops: &[Operand<'_, Location>]| {
            assert_eq!(ops.len(), 1, "{bits:04x}");
            let result = ops[0];
            assert_eq!(result.source.occurrence, Always);
            assert_eq!(
                result.source.kind,
                if read { Read } else { Write },
                "{bits:04x}"
            );
            assert_eq!(
                result.bytes,
                Ok(ByteSpan::new(start, n).unwrap()),
                "{bits:04x}"
            );
        };
        let bytes = (bits as u16).to_le_bytes();
        let op = decode_thumb_bytes(&bytes).unwrap();
        let a = RegisterAnalysis::<Arm7TdmiThumb>::analyze_with_inputs(
            &[(at.location, op)],
            at,
            &regs,
            &inputs,
        )
        .unwrap();
        check(&a.memory_operands(0).unwrap());
        #[cfg(feature = "arm946e-s")]
        {
            let op = arm946e_s::decode_thumb_bytes(&bytes).unwrap();
            let a = RegisterAnalysis::<arm946e_s::Arm946EsThumb>::analyze_with_inputs(
                &[(at.location, op)],
                at,
                &regs,
                &inputs,
            )
            .unwrap();
            check(&a.memory_operands(0).unwrap());
        }
        total += 1;
    }
    assert_eq!(unpredictable_stores, 769);
    assert_eq!(total, 26_861);
    assert_eq!(total + unpredictable_stores, 27_630);
}

#[test]
fn all_arm_conditions_and_index_modes_use_the_original_predicate() {
    let at = AnalysisPoint::arm(0x8000, Irq);
    let base = at.register_location(Register::new(1).unwrap());
    // P/U/B/W/L vary independently. The four displacements exercise
    // addition, subtraction, low word bits and the 12-bit field limit.
    for cond in 0u32..15 {
        for flags in 0u32..32 {
            for offset in [0, 1, 4, 4095] {
                let bits = (cond << 28) | 0x0401_0000 | (flags << 20) | offset;
                let addr = if flags & 16 == 0 {
                    0x2000
                } else if flags & 8 != 0 {
                    0x2000 + offset
                } else {
                    0x2000 - offset
                };
                let byte = flags & 4 != 0;
                let read = flags & 1 != 0;
                let check = |placed: &[arm7::Operand]| {
                    assert_eq!(placed.len(), 1);
                    let operand = &placed[0];
                    assert_eq!(
                        operand.source.occurrence,
                        if cond == 14 { Always } else { Conditional }
                    );
                    assert_eq!(operand.source.kind, if read { Read } else { Write });
                    let t = operand.transfer.unwrap();
                    assert_eq!(t.effective_address, addr, "{bits:08x}");
                    let expected = if byte {
                        ByteSpan::new(addr, 1)
                    } else {
                        ByteSpan::new(addr & !3, 4)
                    };
                    assert_eq!(t.bytes, expected.unwrap(), "{bits:08x}");
                    let rotation = if read && !byte { 8 * (addr % 4) } else { 0 };
                    assert_eq!(u32::from(t.rotate_right_bits), rotation);
                };
                let bytes = bits.to_le_bytes();
                let read_base = |r| (r == base).then_some(0x2000);
                let op = decode_arm_bytes(&bytes).unwrap();
                check(&arm7::arm_operands(&op, at, read_base).unwrap());
                #[cfg(feature = "arm946e-s")]
                {
                    let op = arm946e_s::decode_arm_bytes(&bytes).unwrap();
                    check(
                        &program_analysis::memory::arm946::arm_operands(&op, at, read_base)
                            .unwrap(),
                    );
                }
            }
        }
    }
}
