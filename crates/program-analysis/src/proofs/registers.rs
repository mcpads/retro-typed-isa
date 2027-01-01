//! Symbolic witnesses for register views and bounds. Read all components
//! from the same incoming value, before either side of an exchange changes.
use crate::RegisterValue;

#[kani::proof]
fn address_bounds() {
    let min: u32 = kani::any();
    let max: u32 = kani::any();
    let delta: i32 = kani::any();
    let width: u32 = kani::any();
    let v = RegisterValue::<u8>::UnsignedRange { min, max };
    let first = i64::from(min) + i64::from(delta);
    let end = i64::from(max) + i64::from(delta) + i64::from(width);
    let span = v.access_span(delta, width);
    if min <= max && width != 0 && first >= 0 && end <= 1i64 << 32 {
        let s = span.unwrap();
        assert_eq!(i64::from(s.first()), first);
        assert_eq!(i64::from(s.last()) + 1, end);
    } else {
        assert!(span.is_none());
    }
}

#[cfg(feature = "arm7tdmi")]
#[kani::proof]
fn signed_offsets() {
    use RegisterValue::{Constant, EntryOffset, Unknown, UnsignedRange};
    let x: u32 = kani::any();
    let min: u32 = kani::any();
    let max: u32 = kani::any();
    let d: i32 = kani::any();
    kani::assume(min <= x && x <= max);
    let shifted = (i64::from(x) + i64::from(d)).rem_euclid(1i64 << 32) as u32;
    let range = UnsignedRange::<u8> { min, max }.add_signed(d);
    if i64::from(min) + i64::from(d) < 0 || i64::from(max) + i64::from(d) > i64::from(u32::MAX) {
        assert_eq!(range, Unknown);
    } else {
        assert!(range.unsigned_range().unwrap().contains(&shifted));
    }
    assert_eq!(Constant::<u8>(x).add_signed(d), Constant(shifted));
    let offset: i32 = kani::any();
    let base: u8 = kani::any();
    let address = EntryOffset { base, offset }.add_signed(d);
    let sum = i64::from(offset) + i64::from(d);
    match i32::try_from(sum) {
        Ok(n) => assert_eq!(address.offset_from(&base), Some(n)),
        Err(_) => assert_eq!(address, Unknown),
    }
}

#[cfg(feature = "v30")]
#[kani::proof]
fn v30_halves() {
    use crate::RegisterProfile;
    use v30::{
        AnalysisPoint, CodeLocation, Instruction, InterruptState,
        Location::{Register8 as Byte, Register16 as Word},
        Operand, Register8 as B, Register16 as W, V30,
    };
    let at = AnalysisPoint::new(CodeLocation { seg: 0, off: 0 }, InterruptState::Enabled);
    let old: u16 = kani::any();
    let n: u8 = kani::any();
    let high: bool = kani::any();
    let r = if high { B::AH } else { B::AL };
    let mov = Instruction::Mov {
        dest: Operand::Reg8(r),
        src: Operand::Imm8(n),
    };
    let read = |l: &v30::Location| (*l == Word(W::AX)).then_some(u32::from(old));
    let got = V30::overlapping_constant(&mov, &at, &Word(W::AX), &Byte(r), read);
    let (hi, lo) = (u32::from(old) / 256, u32::from(old) % 256);
    assert_eq!(
        got,
        Some(if high {
            256 * u32::from(n) + lo
        } else {
            256 * hi + u32::from(n)
        })
    );
    assert_eq!(
        V30::overlapping_constant(&mov, &at, &Word(W::AX), &Byte(r), |_| None),
        None
    );
    let swap = Instruction::Xchg {
        a: Operand::Reg8(B::AL),
        b: Operand::Reg8(B::AH),
    };
    assert_eq!(
        V30::combined_constant(&swap, &at, &Word(W::AX), read),
        Some(256 * lo + hi)
    );
}

#[cfg(feature = "m68000-core")]
#[kani::proof]
fn data_register() {
    use crate::RegisterProfile;
    use m68000::{
        AnalysisPoint, CodeLocation, DataRegister::D0, EffectiveAddress, Immediate, Instruction,
        Location, Mc68000, OperandSize, PrivilegeMode,
    };
    let point = AnalysisPoint::new(CodeLocation::new(0), PrivilegeMode::Supervisor);
    let old: u32 = kani::any();
    let n: u16 = kani::any();
    let (size, imm, bytes, radix) = if kani::any() {
        (OperandSize::Byte, Immediate::Byte(n as u8), 1, 256)
    } else {
        (OperandSize::Word, Immediate::Word(n), 2, 65536)
    };
    let reg = |byte_len| Location::DataRegister {
        register: D0,
        byte_len,
    };
    let op = Instruction::Move {
        size,
        source: EffectiveAddress::Immediate(imm),
        destination: EffectiveAddress::DataRegister(D0),
    };
    let got = Mc68000::overlapping_constant(&op, &point, &reg(4), &reg(bytes), |l| {
        (*l == reg(4)).then_some(old)
    });
    assert_eq!(got, Some(old / radix * radix + u32::from(n) % radix));
}

#[cfg(feature = "w65c816")]
#[kani::proof]
fn hidden_b() {
    use crate::RegisterProfile;
    use w65c816::{
        AccumulatorView::*, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::*, W65C816M8X16 as Cpu, Width::Sixteen,
    };
    let at = AnalysisPoint::new(CodeLocation::new(0x80, 0), CpuMode::NATIVE_M8_X16);
    let lo: u8 = kani::any();
    let hi: Option<u8> = kani::any();
    let op = w65c816::Instruction {
        mnemonic: w65c816::Mnemonic::Tax,
        mode: w65c816::AddressingMode::Implied,
        operand: w65c816::Operand::None,
    };
    let got = Cpu::constant(&op, &at, &Register(X(Sixteen)), |l| match *l {
        Register(Accumulator(Low)) => Some(u32::from(lo)),
        Register(Accumulator(High)) => hi.map(u32::from),
        _ => None,
    });
    assert_eq!(got, hi.map(|n| 256 * u32::from(n) + u32::from(lo)));
}

#[cfg(all(feature = "z80-core", feature = "sm83-core"))]
#[kani::proof]
fn carry_into_b() {
    use crate::RegisterProfile;
    let hi: Option<u8> = kani::any();
    let lo: Option<u8> = kani::any();
    let next = hi
        .zip(lo)
        .map(|(a, b)| (256 * u32::from(a) + u32::from(b) + 1) % 65536);
    {
        use sm83::{
            ByteRegister::{B, C},
            Instruction,
            Location::Register as R,
            Register16::Bc,
            Sm83,
        };
        let read = |r: &sm83::Location| {
            match r {
                R(B) => hi,
                R(C) => lo,
                _ => None,
            }
            .map(u32::from)
        };
        let get = |r| Sm83::constant(&Instruction::Increment16(Bc), &0, &R(r), read);
        assert_eq!(get(B), next.map(|x| x / 256));
        assert_eq!(get(C), next.map(|x| x % 256));
    }
    {
        use z80::{
            ByteRegister::{B, C},
            Instruction,
            Location::ByteRegister as R,
            Register16::Bc,
            Z80,
        };
        let read = |r: &z80::Location| {
            match r {
                R(B) => hi,
                R(C) => lo,
                _ => None,
            }
            .map(u32::from)
        };
        let get = |r| Z80::constant(&Instruction::IncRR(Bc), &0, &R(r), read);
        assert_eq!(get(B), next.map(|x| x / 256));
        assert_eq!(get(C), next.map(|x| x % 256));
    }
}

// Isolate the snapshot operation from the set implementation. Encode
// eight possible definitions as a bit mask. Specify their membership
// one origin at a time, including an arrival shared with a predecessor.
#[kani::proof]
#[kani::unwind(10)]
fn retained_predecessors() {
    use crate::join_cell;
    use std::sync::Arc;

    let a: u8 = kani::any();
    let b: u8 = kani::any();
    let left = Arc::new(a);
    let right = Arc::new(b);
    let mut arrival = left.clone();
    let union = |to: &mut u8, from: &u8| {
        let old = *to;
        *to |= *from;
        *to != old
    };
    assert!(!join_cell(&mut arrival, &left, union));
    assert_eq!(*arrival, a);
    let changed = join_cell(&mut arrival, &right, union);
    assert_eq!(*left, a);
    assert_eq!(*right, b);
    let mut added = false;
    for origin in 0..8 {
        let includes = |mask: u8| mask & (1 << origin) != 0;
        assert_eq!(includes(*arrival), includes(a) || includes(b));
        added |= includes(b) && !includes(a);
    }
    assert_eq!(changed, added);
}
