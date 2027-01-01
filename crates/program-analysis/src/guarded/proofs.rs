//! Test production path selection against the instruction's two outcomes,
//! using a separate successor PC and an arbitrary post-slot T.

#[cfg(feature = "sh2-core")]
#[kani::proof]
fn guarded_delayed_branch_paths() {
    use super::{Edge, Guard, Key};
    use sh2::{Instruction, Sh2};

    let before: bool = kani::any();
    let after: bool = kani::any();
    let when_set: bool = kani::any();
    let disp: i8 = kani::any();
    let instruction = if when_set {
        Instruction::Bts { disp }
    } else {
        Instruction::Bfs { disp }
    };
    let taken = Sh2::taken(&instruction, u8::from(before));
    let owner = Key {
        flags: u8::from(before),
        pending: None,
    };
    let slot = owner
        .successor(
            owner.flags,
            taken,
            Edge::Slot(typed_isa_core::DelaySlotExecution::Always),
            None,
            None,
            &0x1002u32,
        )
        .unwrap();
    assert_eq!(slot.flags, u8::from(before));
    // SH-2 §6.1.13. A zero displacement joins the two destinations.
    let sequential = 0x1004u32;
    let target = (0x1004 + 2 * i32::from(disp)) as u32;
    let selected = if before == when_set {
        target
    } else {
        sequential
    };
    let queried = if kani::any() { target } else { sequential };
    let expected = (queried == selected).then_some(Key {
        flags: u8::from(after),
        pending: None,
    });
    let actual = slot.successor(
        u8::from(after),
        None,
        Edge::Direct,
        Some(&target),
        Some(&sequential),
        &queried,
    );
    assert_eq!(actual, expected);
    #[cfg(feature = "sh4-core")]
    {
        use sh4::{AnalysisPoint, FloatBank, GeneralRegisterBank::Primary, Sh4Pr1Sz1};
        // The raw target is context-free until the slot has been composed.
        let raw = |pc| AnalysisPoint::new(pc, Primary, FloatBank::Unknown, None);
        let composed =
            AnalysisPoint::for_profile::<Sh4Pr1Sz1>(queried, Primary, FloatBank::Alternate);
        let result = slot.successor(
            u8::from(after),
            None,
            Edge::Direct,
            Some(&raw(target)),
            Some(&raw(sequential)),
            &composed,
        );
        assert_eq!(result, expected);
    }
}

#[cfg(any(
    feature = "rp2a03",
    feature = "w65c816",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "v30",
    feature = "i386"
))]
#[kani::proof]
#[kani::unwind(34)]
fn guarded_partial_status_membership() {
    // State the permitted assignments by the independent bits in each
    // profile, then require equality only at retained positions.
    let candidate = kani::any::<u8>() & 31;
    let (domain, allowed) = match kani::any::<u8>() {
        0 => (0x1, candidate == 0),                      // MIPS
        1 => (0x3, candidate < 2),                       // SH T
        2 => (0x55, matches!(candidate, 0 | 2 | 4 | 6)), // SM83 Z and C
        3 => (0xffff, candidate < 16),
        _ => (u32::MAX, true), // including separate parity
    };
    let retained = kani::any::<u8>() & 31;
    let value: u8 = kani::any();
    let compatible = |bit: u8| retained & bit == 0 || candidate & bit == value & bit;
    let expected = allowed
        && compatible(16)
        && compatible(8)
        && compatible(4)
        && compatible(2)
        && compatible(1);
    let set = super::status::matching(domain, retained, retained & value);
    assert_eq!(set & (1 << candidate) != 0, expected);
}

#[kani::proof]
fn parity_projection() {
    // Arbitrary sets include the empty set, the top bit by itself,
    // and unions of states which differ in parity alone.
    let set: u32 = kani::any();
    let index = kani::any::<u8>() % 16;
    let present = |i| set & (1u32 << i) != 0;
    let projected = super::without_parity(set);
    assert_eq!(
        projected & (1 << index) != 0,
        present(index) || present(index + 16)
    );
}

// A concrete execution is either a transfer (with an opaque destination
// for links) or the PC+8 continuation. Take the union of the two when
// the register condition is unknown, even at equal PCs.
#[kani::proof]
fn conditional_slot_roles() {
    use super::{Edge, Key};
    use typed_isa_core::DelaySlotExecution::*;
    let link: bool = kani::any();
    let likely: bool = kani::any();
    let outcome: Option<bool> = kani::any();
    let miss = outcome != Some(true);
    let take = outcome != Some(false);
    let next = 8_u32;
    let target = if kani::any() { next } else { 12 };
    let at = if kani::any() { next } else { target };
    let execution = Some(if likely { WhenTransferOccurs } else { Always });
    let owner = Key {
        flags: 0,
        pending: None,
    };
    let from_owner = |slot| {
        owner.successor(
            0,
            outcome,
            Edge::new(execution, false, slot, link),
            Some(&target),
            Some(&next),
            if slot { &4 } else { &next },
        )
    };
    if likely {
        assert_eq!(from_owner(false), miss.then_some(owner));
    }
    let slot = from_owner(true);
    assert_eq!(slot.is_some(), take || !likely);
    let through = slot.and_then(|key| {
        if link && at != next {
            return None;
        }
        key.successor(
            0,
            None,
            Edge::new(execution, true, false, link),
            Some(&target),
            Some(&next),
            &at,
        )
    });
    let sequential = !likely && miss && at == next;
    let transfer = !link && take && at == target;
    assert_eq!(through, (sequential || transfer).then_some(owner));
}

// A finite certificate value must survive a round trip through its
// specified byte or word storage without losing any bits.
#[cfg(feature = "w65c816")]
#[kani::proof]
fn wdc_certificate_widths() {
    use super::Guard;
    use w65c816::{
        AccumulatorView::{Full, High, Low},
        Location::Register,
        RegisterLocation::*,
        W65C816M8X8 as Cpu,
        Width::{Eight, Sixteen},
    };
    let n: u32 = kani::any();
    let byte = match kani::any::<u8>() % 8 {
        0 => Accumulator(High),
        1 => Accumulator(Low),
        2 => X(Eight),
        3 => Y(Eight),
        4 => DataBank,
        5 => ProgramBank,
        6 => XHigh,
        _ => YHigh,
    };
    let word = match kani::any::<u8>() % 5 {
        0 => Accumulator(Full),
        1 => X(Sixteen),
        2 => Y(Sixteen),
        3 => DirectPage,
        _ => StackPointer,
    };
    assert_eq!(Cpu::fits_value(&Register(byte), n), n == u32::from(n as u8));
    assert_eq!(
        Cpu::fits_value(&Register(word), n),
        n == u32::from(n as u16)
    );
}
