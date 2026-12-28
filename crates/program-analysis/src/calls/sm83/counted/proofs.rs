use super::{B, Byte, ByteSpan, I, IndirectAddress, Iteration, Origin, Register16, cursor_fits};
use ::sm83::ByteOperand::C;

#[kani::proof]
fn cursor_end() {
    let start: u16 = kani::any();
    let len: u16 = kani::any();
    let admitted = ByteSpan::new(start.into(), len.into()).is_some_and(cursor_fits);
    let next = u32::from(start) + u32::from(len);
    assert_eq!(admitted, len > 0 && next < 65536);
}

// Compare six consecutive one-byte operations with their projections.
// Encode the ordered data subsequence in radix 8 with nonzero digits.
#[kani::proof]
#[kani::unwind(7)]
fn body_and_flags() {
    let kind: u8 = kani::any();
    kani::assume(kind < 3);
    let (byte, required) = match kind {
        0 => (Byte::Fill, 0o4),
        1 => (Byte::Copy, 0o123),
        _ => (Byte::Loaded, 0o23), // mapping has already delivered A
    };
    let mut state = Iteration {
        byte,
        decrement: None,
    };
    let mut ok = true;
    let mut digits = 0u32;
    let mut count = 0;
    let mut dec = 0;
    for pc in 0..6 {
        let op = kani::any::<u8>() & 7;
        let instruction = match op {
            0 => I::Nop,
            1 => I::LoadAFromIndirect(IndirectAddress::HlIncrement),
            2 => I::LoadIndirectFromA(IndirectAddress::De),
            3 => I::Increment16(Register16::De),
            4 => I::LoadIndirectFromA(IndirectAddress::HlIncrement),
            5 => I::Increment8(C),
            6 => I::LoadIndirectFromA(IndirectAddress::HlDecrement),
            _ => I::Decrement8(B),
        };
        ok &= state.consume(pc, instruction);
        if op == 7 {
            count += 1;
            dec = pc;
        } else if op != 0 {
            digits = 8 * digits + u32::from(op);
        }
    }
    let flags: Option<u16> = kani::any();
    let actual = ok && state.complete(flags.map(Origin::FlagWrite));
    assert_eq!(
        actual,
        digits == required && count == 1 && flags == Some(dec)
    );
}
