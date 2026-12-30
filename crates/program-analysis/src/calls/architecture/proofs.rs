//! Independent checks at the boundary between a symbolic memory operand
//! and the footprint submitted for storage translation.
use super::RegisterValue;
#[cfg(any(feature = "allegrex", feature = "sh2", feature = "sh4"))]
use super::{ByteSpan, Machine, RegisterValues};

// For every choice of inputs and every written byte, the 32-bit address
// must survive the interval approximation. A split at zero may widen it.
#[kani::proof]
fn indexed_byte() {
    let range = || {
        let (min, arg, max): (u32, u32, u32) = kani::any();
        kani::assume(min <= arg && arg <= max);
        (
            RegisterValue::<()>::UnsignedRange { min, max },
            u64::from(arg),
        )
    };
    let (base, a) = range();
    let (index, b) = range();
    let (width, lane): (u8, u8) = kani::any();
    kani::assume(lane < width);
    let actual = super::indexed_span(base, index, width).unwrap();
    let byte = (a + b + u64::from(lane)) as u32;
    assert!(actual.first() <= byte && byte <= actual.last());
}

#[cfg(any(feature = "allegrex", feature = "sh2", feature = "sh4"))]
fn project<S: Machine>(base: S::Location, value: u32, memory: S::Location) -> ByteSpan {
    let registers = RegisterValues(vec![(base, RegisterValue::Constant(value))]);
    S::store_bytes(&memory, S::span(&memory, &registers)).unwrap()
}

// SH-1/SH-2/SH-DSP manual, register indirect with pre-decrement,
// and SH-4 software manual, addressing modes. On normal completion
// the last byte is one below the original base. An unaligned crossing
// that cannot be covered by one interval must include both endpoints.
#[cfg(any(feature = "sh2", feature = "sh4"))]
fn before(base: u32, width: u8, bytes: ByteSpan) {
    let first = (i64::from(base) - i64::from(width)) as u32;
    let last = (i64::from(base) - 1) as u32;
    if first <= last {
        assert_eq!((bytes.first(), bytes.last()), (first, last));
    } else {
        assert_eq!((bytes.first(), bytes.last()), (0, u32::MAX));
    }
}

#[cfg(feature = "sh2")]
#[kani::proof]
#[kani::unwind(3)]
fn sh2_before_store() {
    use sh2::{Addressing, Location, MemoryLocation, Register, Sh2};
    let (value, byte_len): (u32, u8) = kani::any();
    kani::assume(matches!(byte_len, 1 | 2 | 4));
    let address = MemoryLocation {
        addressing: Addressing::PreDecrement(Register::R5),
        byte_len,
    };
    let span = project::<Sh2>(
        Location::Register(Register::R5),
        value,
        Location::Memory(address),
    );
    before(value, byte_len, span);
}

#[cfg(feature = "sh4")]
#[kani::proof]
#[kani::unwind(3)]
fn sh4_before_store() {
    use sh4::{Addressing, GeneralRegisterLocation, Location, MemoryLocation, Register, Sh4Pr0Sz1};
    let (value, byte_len): (u32, u8) = kani::any();
    kani::assume(matches!(byte_len, 1 | 2 | 4 | 8));
    let r = GeneralRegisterLocation::Primary(Register::R5);
    let address = MemoryLocation {
        addressing: Addressing::PreDecrement(r),
        byte_len,
    };
    let span = project::<Sh4Pr0Sz1>(Location::General(r), value, Location::Memory(address));
    before(value, byte_len, span);
}

// ALLEGREX Instruction Manual pp. 88, 90. Number bytes in increasing
// address order. SWL ends at the effective byte and SWR starts there.
#[cfg(feature = "allegrex")]
#[kani::proof]
#[kani::unwind(3)]
fn allegrex_store_lanes() {
    use ::allegrex::{
        Allegrex, GeneralRegister, Location, MemoryAddress, MemoryLocation, MemoryWidth,
    };
    use typed_isa_core::ByteSelection;
    let (value, offset, left): (u32, i16, bool) = kani::any();
    let base = GeneralRegister::new(5).unwrap();
    let operand = MemoryLocation {
        address: MemoryAddress { base, offset },
        width: MemoryWidth::Merge(4),
        selection: if left {
            ByteSelection::Through { element_bytes: 1 }
        } else {
            ByteSelection::From { element_bytes: 1 }
        },
    };
    let bytes = project::<Allegrex>(
        Location::GeneralRegister(base),
        value,
        Location::Memory(operand),
    );
    let point = (i64::from(value) + i64::from(offset)) as u32;
    let block = (point / 4) * 4;
    assert_eq!(bytes.first(), if left { block } else { point });
    assert_eq!(bytes.last(), if left { point } else { block + 3 });
}
