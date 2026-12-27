//! ARM DDI 0100I A5.4. Derive both endpoints by visiting the first
//! and final register, in address-update order, without u32 arithmetic.
use super::*;

#[kani::proof]
fn block_endpoints() {
    use BlockAddressing::*;
    let base: u32 = kani::any();
    let up: bool = kani::any();
    let pre: bool = kani::any();
    let count = 1 + (kani::any::<u8>() & 15);
    let mode = match (up, pre) {
        (true, false) => IncrementAfter,
        (true, true) => IncrementBefore,
        (false, false) => DecrementAfter,
        (false, true) => DecrementBefore,
    };
    let step = if up { 4 } else { -4 };
    let first = i64::from(base) + i64::from(pre) * step;
    let last = first + i64::from(count - 1) * step;
    let lo = first.min(last);
    let hi = first.max(last) + 3;
    let result = block(base, mode, 4 * u32::from(count));
    if lo < 0 || hi > i64::from(u32::MAX) {
        assert_eq!(result, Err(Error::Overflow));
    } else if lo % 4 != 0 {
        assert_eq!(
            result,
            Err(Error::Misaligned {
                address: lo as u32,
                alignment: 4
            })
        );
    } else {
        let t = result.unwrap();
        assert_eq!(i64::from(t.effective_address), lo);
        assert_eq!(i64::from(t.bytes.first()), lo);
        assert_eq!(i64::from(t.bytes.last()), hi);
        assert_eq!(t.rotate_right_bits, 0);
    }
}

// A5.2. The physical input bank must match even when the numeric
// register is identical. Include both write-back address modes.
#[kani::proof]
fn word() {
    use arm7tdmi::{AddressOffsetLocation, Condition, IndexMode, ProcessorMode, RegisterBank};
    let base: u32 = kani::any();
    let offset = kani::any::<u16>() & 4095;
    let load: bool = kani::any();
    let add: bool = kani::any();
    let post: bool = kani::any();
    let known: bool = kani::any();
    let at = AnalysisPoint::arm(0x3000000, ProcessorMode::Irq);
    let sp = RegisterLocation::Banked {
        register: Register::SP,
        bank: RegisterBank::Irq,
    };
    let memory = MemoryLocation {
        address: MemoryAddress::ArmMode2 {
            base: at.register_location(Register::SP),
            offset: AddressOffsetLocation::Immediate(offset),
            add,
            index: if post {
                IndexMode::PostIndexed
            } else {
                IndexMode::PreIndexed
            },
        },
        width: MemoryWidth::Known(4),
    };
    let kind = if load {
        AccessKind::Read
    } else {
        AccessKind::Write
    };
    let instr = ArmInstruction::SingleTransfer {
        condition: Condition::NotEqual,
        load,
        width: arm7tdmi::TransferWidth::Word,
        register: Register::new(0).unwrap(),
        address: arm7tdmi::AddressingMode2 {
            base: Register::SP,
            offset: arm7tdmi::AddressOffset::Immediate(offset),
            add,
            index: if post {
                IndexMode::PostIndexed
            } else {
                IndexMode::PreIndexed
            },
        },
    };
    let result =
        Instruction::Arm(&instr).resolve(at, memory, kind, |r| (known && r == sp).then_some(base));
    let d = if post { 0 } else { i64::from(offset) };
    let sum = i64::from(base) + if add { d } else { -d };
    if !known {
        assert_eq!(result, Err(Error::Unresolved));
    } else if let Ok(address) = u32::try_from(sum) {
        let w = address / 4 * 4;
        let t = result.unwrap();
        assert_eq!(t.effective_address, address);
        assert_eq!(t.bytes.first(), w);
        assert_eq!(t.bytes.last(), w + 3);
        assert_eq!(
            t.rotate_right_bits,
            if load { (address % 4) as u8 * 8 } else { 0 }
        );
    } else {
        assert_eq!(result, Err(Error::Overflow));
    }
}

// DDI 0100I A4.1.26 and A4.1.102. Never turn the pair into two
// independently rotated words, including near the last legal start.
#[cfg(feature = "arm946e-s")]
#[kani::proof]
fn doubleword() {
    use arm7tdmi::{HalfwordOffsetLocation, IndexMode, ProcessorMode};
    let base: u32 = kani::any();
    let displacement: u8 = kani::any();
    let add = kani::any();
    let kind = if kani::any() {
        AccessKind::Read
    } else {
        AccessKind::Write
    };
    let at = AnalysisPoint::arm(0x4000, ProcessorMode::Irq);
    let r = at.register_location(Register::new(4).unwrap());
    let memory = MemoryLocation {
        address: MemoryAddress::ArmMode3 {
            base: r,
            offset: HalfwordOffsetLocation::Immediate(displacement),
            add,
            index: IndexMode::Offset,
        },
        width: MemoryWidth::Known(8),
    };
    let result =
        Instruction::Doubleword { add }.resolve(at, memory, kind, |l| (l == r).then_some(base));
    let d = i64::from(displacement);
    let start = i64::from(base) + if add { d } else { -d };
    if start < 0 || start + 7 > i64::from(u32::MAX) {
        assert_eq!(result, Err(Error::Overflow));
    } else if start % 8 != 0 {
        assert_eq!(
            result,
            Err(Error::Misaligned {
                address: start as u32,
                alignment: 8
            })
        );
    } else {
        let t = result.unwrap();
        assert_eq!(i64::from(t.effective_address), start);
        assert_eq!(i64::from(t.bytes.first()), start);
        assert_eq!(i64::from(t.bytes.last()), start + 7);
        assert_eq!(t.rotate_right_bits, 0);
    }
}
