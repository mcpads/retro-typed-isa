//! NEC U10082E §5.1 and the JR and JAL descriptions.
use typed_isa_core::{ControlAction, ControlTarget, StaticSemantics};
use v810::{DecodeError, Instruction, V810, decode_halfwords, encode_halfwords};

#[kani::proof]
#[kani::unwind(6)]
fn jump_codec() {
    let link: bool = kani::any();
    let high = kani::any::<u16>() & 0x3ff;
    let low = kani::any::<u16>() & !1;
    let first = if link { 0xac00 } else { 0xa800 } | high;
    assert!(matches!(
        decode_halfwords(first, Some(low | 1)),
        Err(DecodeError::ReservedField { first: a, second: b }) if (a, b) == (first, low | 1)
    ));
    let decoded = decode_halfwords(first, Some(low)).unwrap();
    let op = decoded.instruction();
    let upper = if high < 512 {
        i64::from(high)
    } else {
        i64::from(high) - 1024
    };
    let distance = upper * 65536 + i64::from(low);
    match op {
        Instruction::JumpRelative(d) => {
            assert!(!link);
            assert_eq!(i64::from(*d), distance);
        }
        Instruction::JumpAndLink(d) => {
            assert!(link);
            assert_eq!(i64::from(*d), distance);
        }
        _ => panic!("expected JR or JAL"),
    }
    assert_eq!(encode_halfwords(op).unwrap(), (first, Some(low)));
}

// Use the full signed halfword distance independently of the decoder.
fn long_jump(link: bool) {
    let pc = kani::any::<u32>() & !1;
    let index: i32 = kani::any();
    kani::assume((-(1 << 24)..(1 << 24)).contains(&index));
    let distance = i64::from(index) * 2;
    let op = if link {
        Instruction::JumpAndLink(index * 2)
    } else {
        Instruction::JumpRelative(index * 2)
    };
    let flow = V810::semantics(&op, &pc).unwrap().control_flow;
    let dest = (i64::from(pc) + distance) as u32;
    match flow.action {
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(t),
            return_site,
        } => {
            assert!(link);
            assert_eq!(t, dest);
            assert_eq!(return_site, (u64::from(pc) + 4) as u32);
        }
        ControlAction::Transfer {
            target: ControlTarget::Direct(t),
        } => {
            assert!(!link);
            assert_eq!(t, dest);
        }
        _ => panic!("expected a direct jump"),
    }
    assert!(flow.fallthrough.is_none() && flow.delay_slot.is_none());
}

// Keep the two selectors separate to avoid carrying both semantic paths
// through the generated verification conditions.
#[kani::proof]
#[kani::unwind(6)]
fn jr() {
    long_jump(false)
}
#[kani::proof]
#[kani::unwind(6)]
fn jal() {
    long_jump(true)
}

// Keep each condition concrete so the solver only needs to construct
// the PSW reads for that branch. The same PC and displacement can be
// used for all selectors because both are universally quantified.
#[kani::proof]
#[kani::unwind(6)]
fn bcond() {
    use v810::Condition::*;
    let pc = kani::any::<u32>() & !1;
    let n: i8 = kani::any();
    condition(0, Overflow, pc, n);
    condition(1, CarryOrLower, pc, n);
    condition(2, ZeroOrEqual, pc, n);
    condition(3, NotHigher, pc, n);
    condition(4, Negative, pc, n);
    condition(5, Always, pc, n);
    condition(6, LessThan, pc, n);
    condition(7, LessOrEqual, pc, n);
    condition(8, NoOverflow, pc, n);
    condition(9, NoCarryOrNotLower, pc, n);
    condition(10, NotZeroOrNotEqual, pc, n);
    condition(11, Higher, pc, n);
    condition(12, Positive, pc, n);
    condition(14, GreaterOrEqual, pc, n);
    condition(15, GreaterThan, pc, n);
}

fn condition(cc: u16, condition: v810::Condition, pc: u32, n: i8) {
    use crate::inputs::{V810 as REQUIRED, reads};
    use v810::{Location, PswField as Flag};
    let op = Instruction::Branch {
        condition,
        displacement: i16::from(n) * 2,
    };
    let word = 0x8000 | (cc << 9) | (u16::from(n as u8) << 1);
    assert_eq!(encode_halfwords(&op).unwrap(), (word, None));
    let facts = V810::semantics(&op, &pc).unwrap();
    let flags = reads(&facts.location_accesses, |loc| match loc {
        Location::Psw(Flag::Overflow) => 1,
        Location::Psw(Flag::Carry) => 2,
        Location::Psw(Flag::Zero) => 4,
        Location::Psw(Flag::Sign) => 8,
        _ => panic!("unexpected Bcond input"),
    });
    assert_eq!(flags, REQUIRED[usize::from(cc & 7)]);
    let flow = facts.control_flow;
    assert!(flow.delay_slot.is_none());
    assert_eq!(
        flow.fallthrough,
        (cc != 5).then_some((u64::from(pc) + 2) as u32)
    );
    let ControlAction::Transfer {
        target: ControlTarget::Direct(t),
    } = flow.action
    else {
        panic!("expected Bcond")
    };
    assert_eq!(t, (i64::from(pc) + 2 * i64::from(n)) as u32);
}

// The encoding with condition 13 preserves all eight ignored bits.
#[kani::proof]
#[kani::unwind(5)]
fn never() {
    let pc = kani::any::<u32>() & !1;
    let n: i8 = kani::any();
    check_nop(Instruction::Nop, pc, 0);
    if let Some(halfwords) = core::num::NonZeroI8::new(n) {
        check_nop(Instruction::NopWithDisplacement { halfwords }, pc, n);
    }
}

fn check_nop(op: Instruction, pc: u32, n: i8) {
    assert_eq!(
        encode_halfwords(&op).unwrap(),
        (0x9a00 | (u16::from(n as u8) << 1), None)
    );
    let facts = V810::semantics(&op, &pc).unwrap();
    assert!(facts.location_accesses.is_empty());
    assert!(matches!(facts.control_flow.action, ControlAction::Continue));
    assert_eq!(
        facts.control_flow.fallthrough,
        Some((u64::from(pc) + 2) as u32)
    );
    assert!(facts.control_flow.delay_slot.is_none());
}

// NEC U10082E §§2.2.7, 3.2 and Fig. 7-2. Check one arbitrary byte
// of an aligned transfer against all six pages of the cache image.
#[kani::proof]
fn v810_cache_image() {
    use typed_isa_core::StorageRelation::*;
    use v810::{AddressSpace, Location, MemoryLocation, Register};
    let base = Register::new(1).unwrap();
    let displacement: i16 = kani::any();
    let raw: u32 = kani::any();
    let byte_len = match kani::any::<u8>() {
        0 => 1,
        1 => 2,
        _ => 4,
    };
    let byte: u8 = kani::any();
    kani::assume(byte < byte_len);
    let memory = Location::Memory(MemoryLocation {
        space: AddressSpace::Memory,
        base,
        displacement,
        byte_len,
    });
    let selected = |value: u32| {
        let width = u32::from(byte_len);
        let effective = value.wrapping_add_signed(i32::from(displacement));
        let address = effective / width * width + u32::from(byte);
        ((address >> 8).wrapping_sub(value >> 8) & 0x00ff_ffff) < 6
    };
    match V810::storage_relation(&Location::CacheImage(base), &memory) {
        Overlapping => assert!(selected(raw)),
        Disjoint => assert!(!selected(raw)),
        Unknown => assert!(selected(0) != selected(255)),
        Same => unreachable!(),
    }
}
