use super::StackUsage;

#[kani::proof]
fn nested() {
    let mut parent = StackUsage {
        local: kani::any(),
        checked: kani::any(),
        open: kani::any(),
    };
    let child = StackUsage {
        local: kani::any(),
        checked: kani::any(),
        open: kani::any(),
    };
    let depth: u32 = kani::any();
    kani::assume(
        depth <= parent.local && parent.local <= parent.checked && child.local <= child.checked,
    );
    let old = parent;
    let sum = u64::from(depth) + u64::from(child.checked());
    let result = parent.include(depth, child);
    if sum > u64::from(u32::MAX) {
        assert!(result.is_none());
        assert_eq!(parent, old);
    } else {
        assert!(result.is_some());
        assert_eq!(parent.local(), old.local());
        let peak = parent.checked();
        assert!(peak >= old.checked() && u64::from(peak) >= sum);
        assert!(peak == old.checked() || u64::from(peak) == sum);
        assert_eq!(
            parent.bound(),
            (old.bound().is_some() && child.bound().is_some()).then_some(peak)
        );
    }
}
