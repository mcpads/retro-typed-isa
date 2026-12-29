//! ARM DDI 0100I A2.4, A4 LDM (1–3) and STM (1–2), A5.4.
//! Start at the base. In decrementing modes visit the selected registers
//! backwards and step towards lower addresses. This checks byte ownership,
//! without requiring any particular bus transaction order.
use arm7tdmi::{
    AnalysisPoint, BlockAddressing::*, Condition, ProcessorMode as Mode, Register,
    RegisterBank as Bank, RegisterLocation as Physical,
};
use program_analysis::{
    ByteSpan,
    memory::{
        arm7::{self, BlockTransfer},
        arm946,
    },
};
use typed_isa_core::{AccessKind, AccessOccurrence};

fn physical(n: u8, bank: Bank) -> Physical {
    let register = Register::new(n).unwrap();
    match n {
        0..=7 => Physical::Unbanked(register),
        8..=12 => Physical::High {
            register,
            bank: if bank == Bank::Fiq {
                Bank::Fiq
            } else {
                Bank::UserSystem
            },
        },
        13..=14 => Physical::Banked { register, bank },
        15 => Physical::ProgramCounter,
        _ => unreachable!(),
    }
}

fn verify(raw: u32, block: BlockTransfer, bank: Bank, base: u32) {
    let (up, pre, mode) = match raw >> 23 & 3 {
        0 => (false, false, DecrementAfter),
        1 => (true, false, IncrementAfter),
        2 => (false, true, DecrementBefore),
        _ => (true, true, IncrementBefore),
    };
    let load = raw & (1 << 20) != 0;
    let user = raw & (1 << 22) != 0 && !(load && raw & 0x8000 != 0);
    let data = if user { Bank::UserSystem } else { bank };
    let rn = ((raw >> 16) & 15) as u8;
    assert_eq!(block.base, physical(rn, bank));
    assert_eq!(block.addressing, mode);
    assert_eq!(block.condition, Condition::NotEqual);
    assert_eq!(
        block.operand.source.occurrence,
        AccessOccurrence::Conditional
    );
    assert_eq!(
        block.operand.source.kind,
        if load {
            AccessKind::Read
        } else {
            AccessKind::Write
        }
    );

    let mut cursor = i64::from(base);
    let delta = if up { 4 } else { -4 };
    let mut low = u32::MAX;
    let mut high = 0;
    let mut words = block.words.iter();
    for index in 0..16 {
        let reg = if up { index } else { 15 - index };
        if raw & (1 << reg) == 0 {
            continue;
        }
        if pre {
            cursor += delta;
        }
        let at = u32::try_from(cursor).unwrap();
        let word = if up { words.next() } else { words.next_back() }.unwrap();
        assert_eq!(word.register, physical(reg, data), "{raw:08x}");
        assert_eq!(word.bytes, Ok(ByteSpan::new(at, 4).unwrap()), "{raw:08x}");
        low = low.min(at);
        high = high.max(at + 3);
        if !pre {
            cursor += delta;
        }
    }
    assert_eq!(words.len(), 0);
    let aggregate = block.operand.transfer.unwrap();
    assert_eq!(
        (aggregate.bytes.first(), aggregate.bytes.last()),
        (low, high)
    );
    assert_eq!(aggregate.effective_address, low);
    assert_eq!(aggregate.rotate_right_bits, 0);
    let update = (raw & (1 << 21) != 0).then_some(Ok(u32::try_from(cursor).unwrap()));
    assert_eq!(block.write_back, update, "{raw:08x}");
}

// Count register occurrences without executing a transfer. Each free
// bit occurs in half the lists, each required bit in all of them.
fn occurrences(free: u8, required: usize) -> usize {
    required * (1 << free) + usize::from(free) * (1 << (free - 1))
}

#[test]
#[ignore = "long operand sweep, run verification/check.sh sweep"]
fn every_arm_register_list() {
    for (mode, bank, rn, base) in [
        (Mode::Irq, Bank::Irq, 13u8, 0x0300_7f00),
        (Mode::Fiq, Bank::Fiq, 8, 0x0200_0040),
    ] {
        let point = AnalysisPoint::arm(0x0300_0000, mode);
        let input = |reg| (reg == physical(rn, bank)).then_some(base);
        let mut accept = 0;
        let mut words = 0;
        for fields in 0..32u32 {
            for mask in 0..=u16::MAX {
                let raw = 0x1800_0000 | (fields << 20) | (u32::from(rn) << 16) | u32::from(mask);
                let bytes = raw.to_le_bytes();
                let v4 = arm7tdmi::decode_arm_bytes(&bytes);
                let v5 = arm946e_s::decode_arm_bytes(&bytes);
                let write_back = fields & 2 != 0;
                let load = fields & 1 != 0;
                // Empty lists and User-bank write-back are outside the
                // profile. Only a lowest-register store may write back
                // a base present in the list. Exception return uses PC.
                let user_list = fields & 4 != 0 && !(load && mask & 0x8000 != 0);
                let contains_base = mask & (1 << rn) != 0;
                let lower = mask & ((1 << rn) - 1);
                if mask == 0 || (write_back && (user_list || contains_base && (load || lower != 0)))
                {
                    assert!(v4.is_err() && v5.is_err(), "{raw:08x}");
                    continue;
                }
                let four = arm7::arm_block(&v4.unwrap(), point, input)
                    .unwrap()
                    .unwrap();
                let five = arm946::arm_block(&v5.unwrap(), point, input)
                    .unwrap()
                    .unwrap();
                words += four.words.len() + five.words.len();
                verify(raw, four, bank, base);
                verify(raw, five, bank, base);
                accept += 1;
            }
        }
        // Per address mode: four non-writeback forms, the ordinary
        // writeback pair excluding Rn, a store with Rn lowest, and
        // an exception return including PC but excluding Rn.
        assert_eq!(
            accept,
            4 * (4 * 65535 + 2 * 32767 + (1 << (15 - rn)) + 16384)
        );
        let per_mode = 4 * occurrences(16, 0)
            + 2 * occurrences(15, 0)
            + occurrences(15 - rn, 1)
            + occurrences(14, 1);
        assert_eq!(words, 2 * 4 * per_mode);
    }
}
