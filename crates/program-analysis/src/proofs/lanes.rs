//! Partial little-endian MIPS transfers select byte or word lanes.
//! MC68000 separates the A7 increment from the actual transfer width.

#[cfg(any(feature = "allegrex-core", feature = "psx-r3000a-core"))]
fn endpoints(base: u32, disp: i16, element: u32, left: bool) -> (u32, u32) {
    let ea = (i64::from(base) + i64::from(disp)).rem_euclid(1 << 32) as u32;
    let lane = ea / element;
    let first = if left { lane / 4 * 4 } else { lane };
    let last = if left { lane } else { lane / 4 * 4 + 3 };
    (first * element, last * element + (element - 1))
}

#[cfg(feature = "psx-r3000a-core")]
#[kani::proof]
fn psx_merge() {
    use psx_r3000a::{MemoryLocation, MergeSide, Register};
    let base = kani::any();
    let displacement = kani::any();
    let left = kani::any();
    let m = MemoryLocation {
        base: Register::A0,
        displacement,
        byte_len: 4,
        merge: Some(if left {
            MergeSide::Left
        } else {
            MergeSide::Right
        }),
    };
    let bytes = crate::alignment::psx_span(m, |r| (r == Register::A0).then_some(base)).unwrap();
    assert_eq!(
        (bytes.first(), bytes.last()),
        endpoints(base, displacement, 1, left)
    );
}

#[cfg(feature = "allegrex-core")]
#[kani::proof]
fn allegrex_merge() {
    use allegrex::{GeneralRegister, MemoryAddress, MemoryLocation, MemoryWidth, Reference};
    use typed_isa_core::ByteSelection::{From, Through};
    let base = kani::any();
    let offset: i16 = kani::any();
    let left = kani::any();
    let element_bytes = if kani::any() { 4 } else { 1 };
    kani::assume(element_bytes == 1 || offset & 3 == 0);
    let m = MemoryLocation {
        address: MemoryAddress {
            base: GeneralRegister::A0,
            offset,
        },
        width: MemoryWidth::Merge(4 * element_bytes),
        selection: if left {
            Through { element_bytes }
        } else {
            From { element_bytes }
        },
    };
    let (lo, hi) = endpoints(base, offset, element_bytes.into(), left);
    assert_eq!(
        m.resolve(base),
        Some(Reference::Memory {
            address: lo,
            byte_len: (hi - lo + 1) as u8
        })
    );
}

#[cfg(feature = "m68000-core")]
#[kani::proof]
fn stack_step() {
    use crate::alignment::{Error, mc68000::layout};
    use m68000::{
        AddressRegisterLocation as Bank, AnalysisPoint, CodeLocation, Location, MemoryAddress,
        MemoryLocation, PrivilegeMode,
    };
    let base: u32 = kani::any();
    let at = AnalysisPoint::new(CodeLocation::new(0x1000), PrivilegeMode::Supervisor);
    let r = Bank::SupervisorStackPointer;
    let m = MemoryLocation {
        address: MemoryAddress::Predecrement(r),
        element_byte_len: 1,
        element_count: 1,
        stride: 1,
    };
    let result = layout(at, m, |l| {
        (l == Location::AddressRegister(r)).then_some(base)
    });
    if base < 2 {
        assert_eq!(result, Err(Error::Overflow));
    } else {
        let bytes = result.unwrap().extent();
        assert_eq!(bytes.first(), base - 2);
        assert_eq!(bytes.last(), base - 2);
    }
}

#[cfg(feature = "sm83-core")]
#[kani::proof]
fn sm83_indirect() {
    use crate::profiles::sm83::address;
    use sm83::{ByteRegister as R, Location::Register, MemoryAddress as M, Register16};
    let b: Option<u8> = kani::any();
    let c: Option<u8> = kani::any();
    let read = |l: &sm83::Location| match *l {
        Register(R::B) => b.map(u32::from),
        Register(R::C) => c.map(u32::from),
        _ => None,
    };
    assert_eq!(
        address(M::HighPageC, read),
        c.map(|n| 0xff00 + u16::from(n))
    );
    assert_eq!(
        address(M::RegisterIndirect(Register16::Bc), read),
        b.zip(c).map(|(hi, lo)| u16::from_be_bytes([hi, lo]))
    );
}

// M68000PRM MOVEM and MOVEP. A successful access fits the logical
// range and one 24-bit bus window. MOVEP leaves holes between bytes.
#[cfg(feature = "m68000-core")]
#[kani::proof]
fn multiple() {
    use crate::alignment::mc68000::layout;
    use m68000::{
        AddressRegister, AddressRegisterLocation as Bank, AnalysisPoint, CodeLocation, Location,
        MemoryAddress as M, MemoryLocation, PrivilegeMode,
    };
    let base: u32 = kani::any();
    let mask: u16 = kani::any();
    let peripheral: bool = kani::any();
    let pre: bool = kani::any();
    let size = if kani::any() { 2u8 } else { 4 };
    let count = if peripheral {
        size
    } else {
        mask.count_ones() as u8
    };
    let r = Bank::Register(AddressRegister::A0);
    let displacement: i16 = kani::any();
    let m = MemoryLocation {
        address: if peripheral {
            M::Displacement {
                base: r,
                displacement,
            }
        } else if pre {
            M::Predecrement(r)
        } else {
            M::Postincrement(r)
        },
        element_byte_len: if peripheral { 1 } else { size },
        element_count: count,
        stride: if peripheral { 2 } else { size },
    };
    let at = AnalysisPoint::new(CodeLocation::new(0x1000), PrivilegeMode::Supervisor);
    let result = layout(at, m, |l| {
        (l == Location::AddressRegister(r)).then_some(base)
    });
    let bytes = i64::from(count) * i64::from(size);
    let low = i64::from(base)
        + if peripheral {
            i64::from(displacement)
        } else if pre {
            -bytes
        } else {
            0
        };
    let high = low
        + if peripheral {
            2 * i64::from(count) - 2
        } else {
            bytes - 1
        };
    let valid = count > 0
        && low >= 0
        && high <= i64::from(u32::MAX)
        && (peripheral || low % 2 == 0)
        && (low >> 24) == (high >> 24);
    assert_eq!(result.is_ok(), valid);
    if let Ok(series) = result {
        let i = u32::from(kani::any::<u8>());
        let part = series.element(i);
        assert_eq!(part.is_some(), i < u32::from(count));
        if let Some(part) = part {
            let start = low + i64::from(i) * if peripheral { 2 } else { i64::from(size) };
            assert_eq!(i64::from(part.first()), start);
            assert_eq!(
                i64::from(part.last()),
                start + if peripheral { 0 } else { i64::from(size) - 1 }
            );
        }
    }
}
