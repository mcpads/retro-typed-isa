//! ARM DDI 0100I A5.4. Increasing memory addresses correspond to
//! increasing selected register numbers even when writeback subtracts.
use super::*;

#[kani::proof]
#[kani::unwind(18)]
fn packed_registers() {
    let mask: u16 = kani::any();
    let mut seen = 0u16;
    for reg in registers_from_bits(mask) {
        let bit = 1u16 << reg.index();
        assert!(seen < bit);
        seen |= bit;
    }
    assert_eq!(seen, mask);
}
