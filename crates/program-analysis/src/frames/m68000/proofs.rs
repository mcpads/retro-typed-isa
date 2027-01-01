//! M68000PRM pp. 4-116 to 4-120. For every immediate the low byte
//! differs from the low byte of some legal incoming word. No unaffected
//! register or existing stack depth depends on that immediate.
use super::*;
use crate::frames::state::Value;
use m68000::Immediate;

#[kani::proof]
#[kani::unwind(5)]
fn immediate_destination() {
    let d = DataRegister::ALL[kani::any::<usize>() % 8];
    let a = A::ALL[usize::from(kani::any::<u8>() % 7)];
    let to_address: bool = kani::any();
    let reset = to_address && kani::any::<bool>();
    let depth = kani::any::<u32>();
    kani::assume(depth <= 0x00ff_fffc && depth.is_multiple_of(2));
    let mut s = Frame::new(&[Data(d), Address(a)]);
    s.reserve(depth).unwrap();
    let frame_pointer: bool = kani::any();
    if frame_pointer {
        s.mark(Address(a));
    }
    let before = s.get(Address(a));
    let payload: u32 = kani::any();
    let (size, data) = match kani::any::<u8>() {
        0 if !to_address => (Size::Byte, Immediate::Byte(payload as u8)),
        1 => (Size::Word, Immediate::Word(payload as u16)),
        _ => (Size::Long, Immediate::Long(payload)),
    };
    let dst = if reset {
        Ea::AddressRegister(A7)
    } else if to_address {
        Ea::AddressRegister(a)
    } else {
        Ea::DataRegister(d)
    };
    let result = movement(&mut s, size, Ea::Immediate(data), dst);
    assert_eq!(result, if reset { Err(Violation::Stack) } else { Ok(()) });
    assert_eq!(s.depth, depth);
    assert!(s.get(Data(d)) == to_address.then_some(Value::Entry(Data(d))));
    assert!(s.get(Address(a)) == if to_address && !reset { None } else { before });
}
