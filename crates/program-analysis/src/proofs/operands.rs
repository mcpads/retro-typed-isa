//! Check storage against widened address equations, using pre-instruction inputs.
#[cfg(feature = "sh4")]
#[kani::proof]
#[kani::unwind(3)]
fn sh4_predecrement() {
    use crate::{alignment::Error, superh::sh4_operands};
    use sh4::{
        Addressing, AnalysisPoint, FloatBank, GeneralRegisterBank, Instruction, Location,
        MemoryLocation, Register, Sh4Pr0Sz0,
    };
    use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};
    // SH-4 MOV.L R3,@-R15. Store the four bytes immediately before SP.
    let sp: u32 = kani::any();
    let at = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        0x1000,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    let op = Instruction::MovLStorePreDec {
        rm: Register::R3,
        rn: Register::R15,
    };
    let r = at.general_register(Register::R15);
    let accesses = [LocationAccess {
        location: Location::Memory(MemoryLocation {
            addressing: Addressing::PreDecrement(r),
            byte_len: 4,
        }),
        kind: AccessKind::Write,
        occurrence: AccessOccurrence::Always,
    }];
    let writes = sh4_operands(&op, at, &accesses, |l| {
        (l == Location::General(r)).then_some(sp)
    });
    assert_eq!(writes.len(), 1);
    let result = writes[0].bytes;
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

#[cfg(feature = "sh2")]
#[kani::proof]
#[kani::unwind(3)]
fn sh2_mac() {
    use crate::superh::sh2_operands;
    use sh2::{Addressing, Instruction, Location, MemoryLocation, Register};
    use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};
    let base: u32 = kani::any();
    let r = Register::new(kani::any::<u8>() & 15).unwrap();
    let (op, byte_len) = if kani::any() {
        (Instruction::MacL { rm: r, rn: r }, 4)
    } else {
        (Instruction::MacW { rm: r, rn: r }, 2)
    };
    let accesses = [LocationAccess {
        location: Location::Memory(MemoryLocation {
            addressing: Addressing::PostIncrement(r),
            byte_len,
        }),
        kind: AccessKind::Read,
        occurrence: AccessOccurrence::Always,
    }];
    let reads = sh2_operands(&op, 0x1000, &accesses, |l| {
        (l == Location::Register(r)).then_some(base)
    });
    mac_reads(&reads, Some(base), byte_len);
}

#[cfg(feature = "sh4")]
#[kani::proof]
#[kani::unwind(3)]
fn sh4_mac() {
    use crate::superh::sh4_operands;
    use sh4::{
        Addressing, AnalysisPoint, FloatBank, GeneralRegisterBank as Bank, Instruction, Location,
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
    let (op, byte_len) = if kani::any() {
        (Instruction::MacL { rm: r, rn: r }, 4)
    } else {
        (Instruction::MacW { rm: r, rn: r }, 2)
    };
    let inputs = [LocationAccess {
        location: Location::Memory(MemoryLocation {
            addressing: Addressing::PostIncrement(at.general_register(r)),
            byte_len,
        }),
        kind: AccessKind::Read,
        occurrence: AccessOccurrence::Always,
    }];
    // Even a callback supplying a value for an unknown bank cannot
    // resolve R0..R7 without a physical register identity.
    let reads = sh4_operands(&op, at, &inputs, |_| Some(base));
    mac_reads(
        &reads,
        (r.index() >= 8 || bank != Bank::Unknown).then_some(base),
        byte_len,
    );
}

#[cfg(any(feature = "sh2", feature = "sh4"))]
fn mac_reads<L>(reads: &[crate::memory::Operand<'_, L>], base: Option<u32>, byte_len: u8) {
    use crate::alignment::Error;
    let width = u64::from(byte_len);
    assert_eq!(reads.len(), 2);
    for (i, read) in reads.iter().enumerate() {
        let Some(addr) = base else {
            assert_eq!(read.bytes, Err(Error::Unresolved));
            continue;
        };
        let start = u64::from(addr) + width * i as u64;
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
}
