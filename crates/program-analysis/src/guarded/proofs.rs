//! Test production path selection against the instruction's two outcomes,
//! using a separate successor PC and an arbitrary post-slot T.

#[cfg(feature = "sh2")]
#[kani::proof]
fn guarded_delayed_branch_paths() {
    use super::{Guard, Key};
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
        .successor(owner.flags, taken, true, None, None, &0x1002u32)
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
        false,
        Some(&target),
        Some(&sequential),
        &queried,
    );
    assert_eq!(actual, expected);
    #[cfg(feature = "sh4")]
    {
        use sh4::{AnalysisPoint, FloatBank, GeneralRegisterBank::Primary, Sh4Pr1Sz1};
        // The raw target is context-free until the slot has been composed.
        let raw = |pc| AnalysisPoint::new(pc, Primary, FloatBank::Unknown, None);
        let composed =
            AnalysisPoint::for_profile::<Sh4Pr1Sz1>(queried, Primary, FloatBank::Alternate);
        let result = slot.successor(
            u8::from(after),
            None,
            false,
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
    feature = "sh2",
    feature = "sh4"
))]
#[kani::proof]
#[kani::unwind(18)]
fn guarded_partial_status_membership() {
    // Each retained bit imposes one independent equality on a candidate.
    let sh: bool = kani::any();
    let retained = kani::any::<u8>() & if sh { 1 } else { 15 };
    let value: u8 = kani::any();
    let candidate = kani::any::<u8>() & 15;
    let compatible = |bit: u8| retained & bit == 0 || candidate & bit == value & bit;
    let expected = if sh {
        candidate < 2 && compatible(1)
    } else {
        compatible(8) && compatible(4) && compatible(2) && compatible(1)
    };
    let set = super::status::matching(if sh { 3 } else { 65535 }, retained, retained & value);
    assert_eq!(set & (1 << candidate) != 0, expected);
}
