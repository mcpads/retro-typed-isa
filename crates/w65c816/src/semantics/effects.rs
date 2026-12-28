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

// WDC §7.1. For any incoming S in page one, a definite relation
// between a page-wrapped frame and a bank-zero span must agree with
// the individual bus addresses, even at a page crossing.
#[kani::proof]
#[kani::unwind(6)]
fn stack_page_against_bank() {
    let s = 256 + i16::from(kani::any::<u8>());
    let n = i16::from(kani::any::<u8>() % 4) + 1;
    let m = i16::from(kani::any::<u8>() % 4) + 1;
    let offset = |len| if kani::any() { 1 } else { 1 - len };
    let a = offset(n);
    let b = if kani::any() {
        offset(m)
    } else {
        i16::from(kani::any::<u8>())
    };
    let frame = MemoryLocation {
        address: MemoryAddress::StackTransfer {
            offset: a as i8,
            wrap: StackWrap::PageOne,
        },
        byte_len: n as u8,
    };
    let bank = MemoryLocation {
        address: if b > 1 {
            MemoryAddress::Effective {
                mode: AddressingMode::StackRelative,
                operand: Operand::Byte(b as u8),
            }
        } else {
            MemoryAddress::StackTransfer {
                offset: b as i8,
                wrap: StackWrap::BankZero,
            }
        },
        byte_len: m as u8,
    };
    let result = memory_relation(&frame, &bank);
    let mut shared = 0;
    for i in 0..n {
        let byte = 256 + ((s + a + i) & 255);
        if s + b <= byte && byte < s + b + m {
            shared += 1;
        }
    }
    match result {
        StorageRelation::Same => assert!(shared == n && shared == m),
        StorageRelation::Disjoint => assert_eq!(shared, 0),
        StorageRelation::Overlapping => assert!(shared != 0 && (shared != n || shared != m)),
        StorageRelation::Unknown => {}
    }
}
