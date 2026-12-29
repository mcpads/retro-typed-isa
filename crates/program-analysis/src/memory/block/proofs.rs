//! Independent, widened arithmetic. The arbitrary index witnesses any
//! individual visit. The arbitrary candidate also checks absence and gaps.
use super::{
    Block, Exit, Phase, Policy, W65Entry, Z80Entry,
    cursor::{Cursor, Motion},
};
use crate::{ByteSpan, alignment::Error};
use typed_isa_core::AccessOccurrence::{Always, Conditional};

fn circular(start: u16, subtract: bool, delta: u32, modulus: u32) -> u32 {
    let n = i64::from(start);
    let d = i64::from(delta);
    let x = if subtract { n - d } else { n + d };
    x.rem_euclid(i64::from(modulus)) as u32
}

#[kani::proof]
fn coverage_and_first_visit() {
    let origin: u16 = kani::any();
    let narrow: bool = kani::any();
    let bank = u32::from(kani::any::<u8>()) * 65536;
    let period = if narrow { 256 } else { 65536 };
    kani::assume(u32::from(origin) < period);
    let direction = match kani::any::<u8>() % 4 {
        0 => Motion::Up,
        1 => Motion::Down,
        2 => Motion::Alternate,
        _ => Motion::Fixed,
    };
    let cursor = Cursor {
        start: bank + u32::from(origin),
        mask: period - 1,
        motion: direction,
    };
    let n = u32::from(kani::any::<u16>()) + 1;
    let i = u32::from(kani::any::<u16>());
    let k = match direction {
        Motion::Up | Motion::Down => i,
        Motion::Alternate => i % 2,
        Motion::Fixed => 0,
    };
    let expected = bank + circular(origin, direction == Motion::Down, k, period);
    assert_eq!(cursor.address(i), expected);
    let seen = cursor.first(expected).unwrap();
    assert!(seen <= i);
    let target: u32 = kani::any();
    let first = cursor.first(target);
    if let Some(t) = first {
        assert!(t < period);
        assert_eq!(cursor.address(t), target);
    }
    let [lo, hi] = cursor.ranges(n);
    let contains = |s: ByteSpan| s.first() <= target && target <= s.last();
    assert_eq!(
        contains(lo.unwrap()) || hi.is_some_and(contains),
        first.is_some_and(|f| f < n)
    );
    if let Some(right) = hi {
        assert!(lo.unwrap().last() + 1 < right.first());
    }
}

#[kani::proof]
fn z80_search_and_transfer() {
    use z80::Instruction::*;
    let (search, reverse): (bool, bool) = kani::any();
    let op = match (search, reverse) {
        (true, true) => Cpdr,
        (true, false) => Cpir,
        (false, true) => Lddr,
        (false, false) => Ldir,
    };
    let (bc, hl, de): (u16, u16, u16) = kani::any();
    let b = Block::z80(
        &op,
        Z80Entry {
            bc,
            hl,
            de: Some(de),
        },
    )
    .unwrap();
    let (low, n) = b.lengths().into_inner();
    assert!(n > 0 && n <= 65536 && n % 65536 == u32::from(bc));
    assert!(low == if search { 1 } else { n });
    let i = u32::from(kani::any::<u16>());
    let step = b.step(i);
    assert_eq!(step.is_some(), i < n);
    if let Some(s) = step {
        assert_eq!(s.read, circular(hl, reverse, i, 65536));
        assert_eq!(s.write, (!search).then(|| circular(de, reverse, i, 65536)));
        assert!(s.occurrence == if search && i > 0 { Conditional } else { Always });
    }
    let result = b.exit(i + 1);
    assert_eq!(result.is_some(), if search { i < n } else { i + 1 == n });
    if let Some(end) = result {
        let Exit::Z80 {
            hl: h,
            de: d,
            bc: r,
        } = end
        else {
            panic!("wrong processor")
        };
        assert_eq!(u32::from(h), circular(hl, reverse, i + 1, 65536));
        assert_eq!(
            u32::from(d.unwrap()),
            circular(de, reverse, if search { 0 } else { i + 1 }, 65536)
        );
        assert_eq!(u32::from(r), circular(bc, true, i + 1, 65536));
    }
}

#[kani::proof]
fn wdc_banks_and_indices() {
    use w65c816::{AddressingMode::BlockMove, CpuMode, Instruction, Mnemonic::*, Operand};
    let mode_id = kani::any::<u8>() % 5;
    let mode = [
        CpuMode::Emulation,
        CpuMode::NATIVE_M8_X8,
        CpuMode::NATIVE_M16_X8,
        CpuMode::NATIVE_M8_X16,
        CpuMode::NATIVE_M16_X16,
    ][usize::from(mode_id)];
    let (x, y, c): (u16, u16, u16) = kani::any();
    let (src, dst, rev): (u8, u8, bool) = kani::any();
    let op = Instruction::new(
        if rev { Mvp } else { Mvn },
        BlockMove,
        Operand::BlockMove {
            source_bank: src,
            destination_bank: dst,
        },
    );
    let result = Block::w65c816(&op, W65Entry { mode, c, x, y });
    let ring = if mode_id < 3 { 256 } else { 65536 };
    if u32::from(x) >= ring || u32::from(y) >= ring {
        assert!(matches!(result, Err(Error::InvalidLayout)));
        return;
    }
    let b = result.unwrap();
    let n = u32::from(c) + 1;
    assert_eq!(b.lengths(), n..=n);
    let i = u32::from(kani::any::<u16>());
    if i < n {
        let s = b.step(i).unwrap();
        assert_eq!(s.read, u32::from(src) * 65536 + circular(x, rev, i, ring));
        assert_eq!(
            s.write,
            Some(u32::from(dst) * 65536 + circular(y, rev, i, ring))
        );
    }
    let Exit::W65c816 {
        c: acc,
        x: s,
        y: d,
        dbr,
    } = b.exit(n).unwrap()
    else {
        panic!("wrong processor")
    };
    assert_eq!((acc, dbr), (65535, dst));
    assert_eq!(u32::from(s), circular(x, rev, n, ring));
    assert_eq!(u32::from(d), circular(y, rev, n, ring));
}

#[kani::proof]
fn hudson_transfer() {
    use huc6280::{Instruction, Operand};
    let opcode = [0x73, 0xc3, 0xd3, 0xe3, 0xf3][usize::from(kani::any::<u8>() % 5)];
    let (source, destination, length, sp): (u16, u16, u16, u8) = kani::any();
    let op = Instruction::from_opcode(
        opcode,
        Operand::BlockTransfer {
            source,
            destination,
            length,
        },
    )
    .unwrap();
    let b = Block::huc6280(&op, sp).unwrap();
    let (lo, n) = b.lengths().into_inner();
    assert!(lo == n && n > 0 && n <= 65536 && n % 65536 == u32::from(length));
    let i = u32::from(kani::any::<u16>());
    kani::assume(i < n);
    let step = b.step(i).unwrap();
    let src = if opcode == 0xf3 { i % 2 } else { i };
    let dst = match opcode {
        0xd3 => 0,
        0xe3 => i % 2,
        _ => i,
    };
    assert_eq!(step.read, circular(source, opcode == 0xc3, src, 65536));
    assert_eq!(
        step.write,
        Some(circular(destination, opcode == 0xc3, dst, 65536))
    );
    assert!(b.exit(n) == Some(Exit::HuC6280 { sp }));
}

// The second read is conditional. Permission still has to cover it,
// including when it wraps around the end of the address space.
#[kani::proof]
#[kani::unwind(5)]
fn conditional_tail() {
    let hl = kani::any::<u16>();
    let b = Block::z80(
        &z80::Instruction::Cpir,
        Z80Entry {
            hl,
            bc: 2,
            de: None,
        },
    )
    .unwrap();
    let first = ByteSpan::new(hl.into(), 1).unwrap();
    let policy = Policy {
        readable: &[first],
        ..Policy::default()
    };
    let failure = b.verify_memory(&policy).unwrap_err();
    assert!(failure.event.phase == Phase::Payload(1));
    assert!(failure.event.occurrence == Conditional);
    assert_eq!(
        failure.event.access.bytes.first(),
        (u32::from(hl) + 1) % 65536
    );
}

mod trace;
