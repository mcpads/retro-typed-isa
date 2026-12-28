//! A run is determined by the M/X widths entering an instruction.
//! Original bytes can stop on either side of any write.
use super::*;
use crate::CpuMode as C;

#[kani::proof]
fn prefix() {
    let original: [u8; 5] = kani::any();
    let [start, end, available, i]: [usize; 4] = kani::any();
    kani::assume(start <= end && available <= original.len());
    let part = original_run(&original[..available], start, end);
    assert_eq!(
        part.len(),
        (end - start).min(available.saturating_sub(start))
    );
    if i < part.len() {
        assert!(start + i < end && start + i < available);
        assert_eq!(part[i], original[start + i]);
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn incoming_widths() {
    let all = [
        C::NATIVE_M16_X16,
        C::NATIVE_M16_X8,
        C::NATIVE_M8_X16,
        C::NATIVE_M8_X8,
        C::Emulation,
    ];
    let ids = kani::any::<[u8; 3]>().map(|i| usize::from(i % 5));
    let modes = ids.map(|i| all[i]);
    let mut i = 0;
    for run in width_runs(&modes) {
        assert!(!run.is_empty());
        assert!(i == 0 || ids[i - 1].min(3) != ids[i].min(3));
        let profile = ids[i].min(3);
        for &m in run {
            assert_eq!(m, modes[i]);
            assert_eq!(ids[i].min(3), profile);
            i += 1;
        }
    }
    assert_eq!(i, 3);
}
