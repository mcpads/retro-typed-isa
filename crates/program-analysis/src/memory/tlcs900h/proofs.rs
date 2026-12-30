//! CPU900H-16, -20, -42, -119–129 and -148. Check the bus interval
//! against wider arithmetic, without using the register transfer functions.
use super::*;
use ::tlcs900h::{GeneralRegister, ImplicitState, MemoryAddress, OperandSize, RegisterLocation};

#[kani::proof]
#[kani::unwind(5)]
fn stack_frame_bus_bytes() {
    let sp: u32 = kani::any();
    let push: bool = kani::any();
    let width = [1u8, 2, 4, 6][kani::any::<usize>() & 3];
    let (head, tail) = resolve(
        MemoryLocation {
            address: if push { Ea::StackPush } else { Ea::Stack },
            byte_len: width,
        },
        AnalysisPoint::new(0),
        |l| matches!(l, L::Implicit(ImplicitState::StackPointer)).then_some(sp),
    )
    .unwrap();
    let count = u64::from(width);
    let space = 1u64 << 24;
    let start = (space + u64::from(sp) - if push { count } else { 0 }) % space;
    let end = start + count;
    assert_eq!(u64::from(head.first()), start);
    assert_eq!(u64::from(head.last()) + 1, end.min(space));
    assert_eq!(tail.is_some(), end > space);
    if let Some(part) = tail {
        assert_eq!(part.first(), 0);
        assert_eq!(u64::from(part.last()) + 1, end - space);
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn signed_register_index() {
    let base_value: u32 = kani::any();
    let offset_value: u32 = kani::any();
    let word: bool = kani::any();
    let base = GeneralRegister::new(0xf0).unwrap();
    let index = GeneralRegister::new(0xf4).unwrap();
    let ea = if word {
        MemoryAddress::IndexedWord { base, index }
    } else {
        MemoryAddress::IndexedByte { base, index }
    };
    let found = address(ea, AnalysisPoint::new(0), |l| match l {
        L::Register(RegisterLocation::Extended {
            register,
            size: OperandSize::Long,
        }) => match register.code() {
            0xf0 => Some(base_value),
            0xf4 => Some(offset_value),
            _ => None,
        },
        _ => None,
    });
    let range = if word { 65536u64 } else { 256 };
    let low = u64::from(offset_value) % range;
    let sum = (1u64 << 32) + u64::from(base_value) + low;
    let full = if low < range / 2 { sum } else { sum - range };
    assert_eq!(u64::from(found.unwrap()), full % (1u64 << 32));
}
