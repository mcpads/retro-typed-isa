//! WDC W65C816S. X controls both index registers independently of M.
use super::*;

#[kani::proof]
fn stack_registers() {
    use Mnemonic::*;
    let m: bool = kani::any();
    let x: bool = kani::any();
    let access = |op| match (m, x) {
        (false, false) => stack_register::<crate::W65C816M16X16>(op),
        (false, true) => stack_register::<crate::W65C816M16X8>(op),
        (true, false) => stack_register::<crate::W65C816M8X16>(op),
        (true, true) => stack_register::<crate::W65C816M8X8>(op),
    };
    let pull: bool = kani::any();
    let a = if m {
        AccumulatorView::Low
    } else {
        AccumulatorView::Full
    };
    let i = if x { Width::Eight } else { Width::Sixteen };
    let n = if x { 1 } else { 2 };
    assert_eq!(
        access(if pull { Pla } else { Pha }),
        (RegisterLocation::Accumulator(a), if m { 1 } else { 2 })
    );
    assert_eq!(
        access(if pull { Plx } else { Phx }),
        (RegisterLocation::X(i), n)
    );
    assert_eq!(
        access(if pull { Ply } else { Phy }),
        (RegisterLocation::Y(i), n)
    );
    assert_eq!(
        access(if pull { Plb } else { Phb }),
        (RegisterLocation::DataBank, 1)
    );
    assert_eq!(
        access(if pull { Pld } else { Phd }),
        (RegisterLocation::DirectPage, 2)
    );
    assert_eq!(access(Phk), (RegisterLocation::ProgramBank, 1));
}
