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
