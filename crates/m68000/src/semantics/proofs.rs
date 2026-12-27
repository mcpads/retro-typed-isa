//! MC68000PRM Table 3-19. Pack the decisions for all 16 NZVC
//! assignments and inspect one possible input bit at a time.
use super::*;

#[kani::proof]
#[kani::unwind(6)]
fn condition_codes() {
    use Condition::*;
    use ConditionCode as Flag;
    const C: u16 = 0xaaaa;
    const V: u16 = 0xcccc;
    const Z: u16 = 0xf0f0;
    const N: u16 = 0xff00;
    let (selected, distance, set) = [
        (Flag::Carry, 1, C),
        (Flag::Overflow, 2, V),
        (Flag::Zero, 4, Z),
        (Flag::Negative, 8, N),
    ][kani::any::<usize>() & 3];
    let check = |condition, truth: u16| {
        let needed = (truth ^ (truth >> distance)) & !set != 0;
        let mut accesses = Vec::with_capacity(3);
        read_condition(&mut accesses, condition);
        let mut present = false;
        for a in &accesses {
            assert_eq!(a.kind, AccessKind::Read);
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            let Location::ConditionCode(f) = a.location else {
                panic!("expected condition code")
            };
            assert_ne!(f, Flag::Extend);
            present |= f == selected;
        }
        assert_eq!(present, needed);
    };
    check(True, u16::MAX);
    check(False, 0);
    check(High, !C & !Z);
    check(LowOrSame, C | Z);
    check(CarryClear, !C);
    check(CarrySet, C);
    check(NotEqual, !Z);
    check(Equal, Z);
    check(OverflowClear, !V);
    check(OverflowSet, V);
    check(Plus, !N);
    check(Minus, N);
    check(GreaterOrEqual, !(N ^ V));
    check(LessThan, N ^ V);
    check(GreaterThan, !Z & !(N ^ V));
    check(LessOrEqual, Z | (N ^ V));
}
