//! ARM DDI 0100I A4.1.2, A4.1.61, A4.1.65 and A5.1. The result
//! columns in the table are N, Z, C, V in that order.
use super::*;

#[test]
fn predicated_add_can_rule_out_both_carry_paths() {
    // ADC r3,r0,r2 with S and CS. With C=0 it is skipped. With C=1 it adds
    // 0+0+1, again leaving C=0. STRCS therefore cannot touch RAM+7.
    let f = facts(
        &[0x20b0_3002, 0x2581_0004],
        &[(reg(0), 0), (reg(1), RAM), (reg(2), 0)],
    );
    let policy = Policy {
        writable: &[ByteSpan::new(RAM + 4, 4).unwrap()],
        protected: &[ByteSpan::new(RAM + 7, 1).unwrap()],
        ..Policy::default()
    };
    let guards = f.arm_predicates();
    assert_eq!(guards.executes(0), None);
    assert_eq!(guards.executes(1), Some(false));
    assert_eq!(f.verify_memory(&policy), blocked(1));
    assert_eq!(guards.verify_memory(&policy), Ok(()));

    // Without r2 the executing case can carry. Retain the denial.
    let f = facts(&[0x20b0_3002, 0x2581_0004], &[(reg(0), 0), (reg(1), RAM)]);
    assert_eq!(f.arm_predicates().executes(1), None);
    assert_eq!(f.arm_predicates().verify_memory(&policy), blocked(1));
}

#[test]
fn carry_and_borrow_are_part_of_the_exact_sum_or_difference() {
    const MAX: u32 = 0x7fff_ffff;
    const MIN: u32 = 0x8000_0000;
    for (op, a, b, c, nzcv) in [
        (0xe0b0_3002, MAX, 0, 1, [true, false, false, true]), // ADCS
        (0xe0d0_3002, 0, u32::MAX, 0, [false, true, false, false]), // SBCS
        (0xe0f0_3002, MAX, MIN, 0, [false, true, true, true]), // RSCS
        // ADCS with RRX. Incoming C supplies both bit 31 and the addend.
        (0xe0b0_3062, MAX, 1, 0, [false, false, false, false]),
        (0xe0b0_3062, MAX, 1, 1, [false, true, true, false]),
    ] {
        let f = facts(
            &[0xe354_0001, op, STR_NE],
            &[(reg(0), a), (reg(2), b), (reg(4), c)],
        );
        let g = f.arm_predicates();
        assert_eq!(
            [Negative, Equal, CarrySet, Overflow].map(|cc| g.condition_before(2, cc)),
            nzcv.map(Some),
            "{op:08x} c={c}"
        );
    }
}

#[test]
fn unknown_carry_keeps_rrx_ambiguous_only_when_the_decision_differs() {
    // CMP r0,r2,RRX with r2=1 compares against either 0 or 0x80000000.
    for (left, ne) in [
        (0, None),
        (0x8000_0000, None),
        (1, Some(true)),
        (2, Some(true)),
    ] {
        let f = facts(&[0xe150_0062, STR_NE], &[(reg(0), left), (reg(2), 1)]);
        assert_eq!(f.arm_predicates().executes(1), ne);
    }
}

#[test]
fn register_shift_zero_is_distinct_from_a_nonzero_multiple_of_32() {
    // MOVS r3,r2,ROR r5. C starts clear. r2 has both endpoint bits set.
    for (count, carry) in [
        (0, false),
        (1, true),
        (2, false),
        (32, true),
        (64, true),
        (256, false),
        (288, true),
    ] {
        let f = facts(
            &[0xe354_0001, 0xe1b0_3572, STR_NE],
            &[(reg(2), 0x8000_0001), (reg(4), 0), (reg(5), count)],
        );
        assert_eq!(
            f.arm_predicates().condition_before(2, CarrySet),
            Some(carry),
            "r5={count}"
        );
    }
}
