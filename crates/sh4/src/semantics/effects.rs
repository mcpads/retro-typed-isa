//! SH-4 REJ09B0318-0600 §§9.28–9.29, both lanes of each DR operand.
use super::*;
use crate::Sh4Pr1Sz0;

#[kani::proof]
#[kani::unwind(3)]
fn double_lanes() {
    let n = kani::any::<u8>() & 14;
    let r = DoubleRegister::new(n).unwrap();
    let (bank, lanes) = if kani::any() {
        (FloatBank::Primary, FloatLaneBank::Primary)
    } else if kani::any() {
        (FloatBank::Alternate, FloatLaneBank::Extended)
    } else {
        (FloatBank::Unknown, FloatLaneBank::CurrentUnknown)
    };
    let at =
        AnalysisPoint::for_profile::<Sh4Pr1Sz0>(kani::any(), GeneralRegisterBank::Unknown, bank);
    let store = kani::any();
    let mut facts = Vec::with_capacity(2);
    if store {
        write_double(&mut facts, at, r);
    } else {
        read_double(&mut facts, at, r);
    }
    assert_eq!(facts.len(), 2);
    let mut seen = 0;
    for a in &facts {
        assert_eq!(a.kind == AccessKind::Write, store);
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        let Location::FloatLane { bank, index } = a.location else {
            panic!("expected DR lane")
        };
        assert_eq!(bank, lanes);
        assert!(index == n || index == n + 1);
        seen |= if index == n { 1 } else { 2 };
    }
    assert_eq!(seen, 3);
}
