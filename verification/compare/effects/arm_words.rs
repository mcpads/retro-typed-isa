//! Preserve each ordered (physical register, first byte, last byte).
//! Decode each raw specimen independently with both exact profiles.
use super::{Rows, multiple::register};
use arm7tdmi::{AnalysisPoint, BlockAddressing::*, ProcessorMode};
use program_analysis::{
    alignment::Error,
    memory::{
        arm7::{self, BlockTransfer},
        arm946,
    },
};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn describe(block: Option<Result<Option<BlockTransfer>, Error>>) -> Vec<u32> {
    let b = match block {
        None | Some(Err(Error::Instruction)) => return vec![0],
        Some(Ok(Some(b))) => b,
        other => panic!("expected a register list: {other:?}"),
    };
    let (up, pre) = match b.addressing {
        IncrementAfter => (1, 0),
        IncrementBefore => (1, 1),
        DecrementAfter => (0, 0),
        DecrementBefore => (0, 1),
    };
    let mut out = vec![
        register(b.base),
        b.condition as u32,
        (b.operand.source.occurrence == AccessOccurrence::Conditional).into(),
        (b.operand.source.kind == AccessKind::Write).into(),
        up,
        pre,
        b.write_back.transpose().unwrap().unwrap_or(0),
    ];
    for word in b.words {
        let bytes = word.bytes.unwrap();
        out.extend([register(word.register), bytes.first(), bytes.last()]);
    }
    out
}

fn arm(bits: u32, mode: ProcessorMode) -> Vec<u32> {
    let raw = bits.to_le_bytes();
    let at = AnalysisPoint::arm(0x0300_0000, mode);
    let v4 = arm7tdmi::decode_arm_bytes(&raw)
        .ok()
        .map(|op| arm7::arm_block(&op, at, |_| Some(0x2000)));
    let v5 = arm946e_s::decode_arm_bytes(&raw)
        .ok()
        .map(|op| arm946::arm_block(&op, at, |_| Some(0x2000)));
    assert_eq!(v4, v5, "{bits:#x} {mode:?}");
    describe(v4)
}

fn thumb(bits: u16, mode: ProcessorMode) -> Vec<u32> {
    let raw = bits.to_le_bytes();
    let at = AnalysisPoint::thumb(0x0300_0000, mode);
    let v4 = arm7tdmi::decode_thumb_bytes(&raw)
        .ok()
        .map(|op| arm7::thumb_block(&op, at, |_| Some(0x2000)));
    let v5 = arm946e_s::decode_thumb_bytes(&raw)
        .ok()
        .map(|op| arm946::thumb_block(&op, at, |_| Some(0x2000)));
    assert_eq!(v4, v5, "{bits:#x} {mode:?}");
    describe(v4)
}

pub(super) fn compare(rows: &mut Rows) {
    use ProcessorMode::*;
    for (id, mode) in [
        (0x10, User),
        (0x11, Fiq),
        (0x12, Irq),
        (0x13, Supervisor),
        (0x17, Abort),
        (0x1b, Undefined),
        (0x1f, System),
    ] {
        for cc in [1, 14] {
            for fields in 0..32 {
                for mask in [0, 0x0030, 0x4010, 0x5f21, 0x6000, 0x2101, 0x9101, 0xffff] {
                    let bits = (cc << 28) | 0x080d_0000 | (fields << 20) | mask;
                    rows.check("arm-words", &[id, cc, fields, mask], arm(bits, mode));
                }
            }
        }
        for (pop, op) in [(0, 0xb400), (1, 0xbc00)] {
            for mask in 1..512 {
                rows.check(
                    "thumb-stack-words",
                    &[id, pop, mask.into()],
                    thumb(op | mask, mode),
                );
            }
        }
    }
    for (load, op) in [(0, 0xc000), (1, 0xc800)] {
        for rn in 0..8u16 {
            for list in 0..256 {
                rows.check(
                    "thumb-list-words",
                    &[load, rn.into(), list.into()],
                    thumb(op | (rn << 8) | list, Irq),
                );
            }
        }
    }
}
