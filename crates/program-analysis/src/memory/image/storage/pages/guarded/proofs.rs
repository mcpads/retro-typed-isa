//! A row denotes concrete assignments. Prove inclusion against arbitrary
//! witnesses and require a concrete counterexample for every rejection.
use super::{GuardedPageState, Values, check::covers, solve::widen};

fn contains(row: &GuardedPageState, flags: u8, bytes: &[u8; 12]) -> bool {
    if row.flags != flags {
        return false;
    }
    for i in 0..12 {
        if let Some(n) = row.values[i]
            && n != bytes[i]
        {
            return false;
        }
    }
    true
}

#[kani::proof]
#[kani::unwind(13)]
fn joint_row_inclusion() {
    let row = || GuardedPageState {
        flags: kani::any::<u8>() % 16,
        values: kani::any(),
    };
    let offer = row();
    let required = row();
    if covers(&offer, &required) {
        let concrete = kani::any();
        if contains(&required, required.flags, &concrete) {
            assert!(contains(&offer, required.flags, &concrete));
        }
    } else {
        let mut witness = [0; 12];
        for i in 0..12 {
            witness[i] = required.values[i].unwrap_or(!offer.values[i].unwrap_or(0));
        }
        assert!(contains(&required, required.flags, &witness));
        assert!(!contains(&offer, required.flags, &witness));
    }
}

// The product row after a forced merge admits both predecessors and
// is contained in every other product row admitting both.
#[kani::proof]
#[kani::unwind(13)]
fn least_common_widening() {
    let row = |values: Values| GuardedPageState { flags: 0, values };
    let left = row(kani::any());
    let right = row(kani::any());
    let alternative = row(kani::any());
    let mut merged = left;
    let changed = widen(&mut merged.values, &right.values);
    assert_eq!(changed, left.values != merged.values);
    assert!(covers(&merged, &left));
    assert!(covers(&merged, &right));
    if covers(&alternative, &left) && covers(&alternative, &right) {
        assert!(covers(&alternative, &merged));
    }
}
