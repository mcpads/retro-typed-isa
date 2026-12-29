//! DDI 0100I A4 LDM/STM and A5.4. The architectural rank is the
//! number of selected lower registers, independent of traversal.
use super::*;
use arm7tdmi::{MemoryWidth, RegisterBank, decode_arm_bytes};
use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};

#[kani::proof]
#[kani::unwind(17)]
fn selected_offsets() {
    let mask: u16 = kani::any();
    let mut seen = 0u16;
    for (r, offset) in register_words(mask) {
        let bit = 1u16 << r.index();
        assert_ne!(mask & bit, 0);
        assert_eq!(seen & bit, 0);
        assert_eq!(offset, 4 * seen.count_ones());
        assert_eq!(offset, 4 * (mask & (bit - 1)).count_ones());
        seen |= bit;
    }
    assert_eq!(seen, mask);
}

// DDI 0100I A5.4. P affects which words are touched, but a final
// base update always advances or retreats by the complete list size.
#[kani::proof]
fn checked_update() {
    use BlockAddressing::*;
    let base: u32 = kani::any();
    let up: bool = kani::any();
    let before: bool = kani::any();
    let mode = match (up, before) {
        (true, false) => IncrementAfter,
        (true, true) => IncrementBefore,
        (false, false) => DecrementAfter,
        (false, true) => DecrementBefore,
    };
    let n = 1 + u32::from(kani::any::<u8>() & 15);
    if let Ok(t) = super::super::block(base, mode, 4 * n) {
        let step = if up { 4 } else { -4 };
        let next = i64::from(base) + step * i64::from(n);
        assert_eq!(
            updated(t.bytes, mode),
            u32::try_from(next).map_err(|_| Error::Overflow)
        );
    }
}

// STMNEDB sp!,{r4,lr}. Start with the architectural aggregate operand
// and check the production resolver and word projection together.
// The Lean comparison separately checks the public placement path.
#[kani::proof]
#[kani::unwind(4)]
fn irq_save() {
    use RegisterLocation::*;
    let base: u32 = kani::any();
    let known: bool = kani::any();
    let at = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    let op = decode_arm_bytes(&0x192d_4010u32.to_le_bytes()).unwrap();
    let sp = Banked {
        register: Register::SP,
        bank: RegisterBank::Irq,
    };
    let source = LocationAccess {
        location: Location::Memory(MemoryLocation {
            address: MemoryAddress::ArmBlock {
                base: sp,
                addressing: BlockAddressing::DecrementBefore,
            },
            width: MemoryWidth::Known(8),
        }),
        kind: AccessKind::Write,
        occurrence: AccessOccurrence::Conditional,
    };
    let op = Instruction::Arm(&op);
    let operands = super::super::resolve(op, at, &[source], |reg| {
        (known && reg == sp).then_some(base)
    });
    let b = project(op, at, operands).unwrap();
    assert_eq!(b.condition, Condition::NotEqual);
    assert_eq!(b.base, sp);
    assert_eq!(b.words.len(), 2);
    assert_eq!(b.words[0].register, Unbanked(Register::new(4).unwrap()));
    assert_eq!(
        b.words[1].register,
        Banked {
            register: Register::LINK,
            bank: RegisterBank::Irq
        }
    );
    let error = if !known {
        Error::Unresolved
    } else if base < 8 {
        Error::Overflow
    } else if base % 4 != 0 {
        Error::Misaligned {
            address: base - 8,
            alignment: 4,
        }
    } else {
        let first = b.words[0].bytes.unwrap();
        let last = b.words[1].bytes.unwrap();
        assert_eq!((first.first(), first.last()), (base - 8, base - 5));
        assert_eq!((last.first(), last.last()), (base - 4, base - 1));
        assert_eq!(b.write_back, Some(Ok(base - 8)));
        return;
    };
    assert_eq!(b.words[0].bytes, Err(error));
    assert_eq!(b.words[1].bytes, Err(error));
    assert_eq!(b.write_back, Some(Err(error)));
}
