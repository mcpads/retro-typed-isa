//! Check storage against widened address equations, using pre-instruction inputs.
#[cfg(feature = "sh4-core")]
#[kani::proof]
#[kani::unwind(3)]
fn sh4_predecrement() {
    use crate::{alignment::Error, superh::sh4_operands};
    use sh4::{
        Addressing, AnalysisPoint, FloatBank, GeneralRegisterBank, Location, MemoryLocation,
        Register, Sh4Pr0Sz0,
    };
    use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};
    // SH-4 MOV.L R3,@-R15. Store the four bytes immediately before SP.
    let sp: u32 = kani::any();
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        0x1000,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    let r = at.general_register(Register::R15);
    let accesses = [LocationAccess {
        location: Location::Memory(MemoryLocation {
            addressing: Addressing::PreDecrement(r),
            byte_len: 4,
        }),
        kind: AccessKind::Write,
        occurrence: AccessOccurrence::Always,
    }];
    let mut writes = sh4_operands(at, &accesses, |l| (l == Location::General(r)).then_some(sp));
    let result = writes.next().unwrap().bytes;
    assert!(writes.next().is_none());
    if sp < 4 {
        assert_eq!(result, Err(Error::Overflow));
    } else if sp % 4 != 0 {
        assert_eq!(
            result,
            Err(Error::Misaligned {
                address: sp - 4,
                alignment: 4
            })
        );
    } else {
        let bytes = result.unwrap();
        assert_eq!(bytes.first(), sp - 4);
        assert_eq!(bytes.last(), sp - 1);
    }
}

#[cfg(feature = "sh2-core")]
#[kani::proof]
#[kani::unwind(3)]
fn sh2_mac() {
    use crate::superh::sh2_operands;
    use sh2::{Addressing, Location, MemoryLocation, Register};
    use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};
    let base: u32 = kani::any();
    let r = Register::new(kani::any::<u8>() & 15).unwrap();
    let byte_len = if kani::any() { 4 } else { 2 };
    let entry = r;
    let operand = |addressing| LocationAccess {
        location: Location::Memory(MemoryLocation {
            addressing,
            byte_len,
        }),
        kind: AccessKind::Read,
        occurrence: AccessOccurrence::Always,
    };
    let accesses = [
        operand(Addressing::PostIncrement(entry)),
        operand(Addressing::Displacement {
            base: entry,
            displacement: u16::from(byte_len),
        }),
    ];
    let reads = sh2_operands(0x1000, &accesses, |l| {
        (l == Location::Register(r)).then_some(base)
    });
    mac_reads(reads, Some(base), byte_len);
}

#[cfg(feature = "sh4-core")]
#[kani::proof]
#[kani::unwind(3)]
fn sh4_mac() {
    use crate::superh::sh4_operands;
    use sh4::{
        Addressing, AnalysisPoint, FloatBank, GeneralRegisterBank as Bank, Location,
        MemoryLocation, Register, Sh4Pr0Sz0,
    };
    use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};
    let bank = if kani::any() {
        Bank::Primary
    } else if kani::any() {
        Bank::Banked
    } else {
        Bank::Unknown
    };
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(0x1000, bank, FloatBank::Unknown);
    let r = Register::new(kani::any::<u8>() & 15).unwrap();
    let base: u32 = kani::any();
    let byte_len = if kani::any() { 4 } else { 2 };
    let entry = at.general_register(r);
    let operand = |addressing| LocationAccess {
        location: Location::Memory(MemoryLocation {
            addressing,
            byte_len,
        }),
        kind: AccessKind::Read,
        occurrence: AccessOccurrence::Always,
    };
    let inputs = [
        operand(Addressing::PostIncrement(entry)),
        operand(Addressing::Displacement {
            base: entry,
            displacement: u16::from(byte_len),
        }),
    ];
    // Even a callback supplying a value for an unknown bank cannot
    // resolve R0..R7 without a physical register identity.
    let reads = sh4_operands(at, &inputs, |_| Some(base));
    mac_reads(
        reads,
        (r.index() >= 8 || bank != Bank::Unknown).then_some(base),
        byte_len,
    );
}

#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
fn mac_reads<'a, L: 'a>(
    mut reads: impl Iterator<Item = crate::memory::Operand<'a, L>>,
    base: Option<u32>,
    byte_len: u8,
) {
    use crate::alignment::Error;
    let width = u64::from(byte_len);
    for i in 0..2u64 {
        let read = reads.next().unwrap();
        let Some(addr) = base else {
            assert_eq!(read.bytes, Err(Error::Unresolved));
            continue;
        };
        let start = u64::from(addr) + width * i;
        let last = start + width - 1;
        if last > u64::from(u32::MAX) {
            assert_eq!(read.bytes, Err(Error::Overflow));
        } else if start & (width - 1) != 0 {
            assert_eq!(
                read.bytes,
                Err(Error::Misaligned {
                    address: start as u32,
                    alignment: u32::from(byte_len)
                })
            );
        } else {
            let bytes = read.bytes.unwrap();
            assert_eq!(u64::from(bytes.first()), start);
            assert_eq!(u64::from(bytes.last()), last);
        }
    }
    assert!(reads.next().is_none());
}
