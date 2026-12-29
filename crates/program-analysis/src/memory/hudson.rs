//! Hudson HuC6280 software manual §§3.3–3.14, BRK and JMP. Logical
//! addresses precede MPR translation. Keep pointer fetches even when
//! the data address depends on unknown memory contents.
use super::{Error, MemoryProfile, Operand, Parts, collect};
use crate::{ByteSpan, RegisterAnalysis};
use ::huc6280::{
    HuC6280, IndexRegister, Location,
    MemoryAddress::*,
    MemoryLocation,
    RegisterLocation::{self, StackPointer, X, Y},
};

impl MemoryProfile for HuC6280 {
    fn changes_mapping(i: &Self::Instruction) -> bool {
        use ::huc6280::{Mnemonic, Operand};
        matches!((i.mnemonic(), i.operand()), (Mnemonic::Tam, Operand::Byte(mask)) if mask != 0)
    }

    fn operands_with<'a>(
        a: &'a RegisterAnalysis<Self>,
        index: usize,
        read: impl Fn(&Location) -> Option<u32> + Copy,
    ) -> Option<Vec<Operand<'a, Location>>> {
        let item = a.graph.facts().instructions().get(index)?;
        Some(scalar(&item.semantics.location_accesses, read))
    }
}

// This local projection needs only one assignment, independent of how
// the graph's arrivals were produced or proposed.
pub(super) fn scalar(
    accesses: &[typed_isa_core::LocationAccess<Location>],
    read: impl Fn(&Location) -> Option<u32> + Copy,
) -> Vec<Operand<'_, Location>> {
    let reg = |r| u8::try_from(read(&Location::Register(r))?).ok();
    collect(accesses, |access| match access.location {
        Location::Memory(m) => Some(resolve(m, reg)),
        Location::HardwarePort(_) => Some(Err(Error::Unsupported)),
        _ => None,
    })
}

// All scalar transfers are at most three bytes. Retain disjoint pieces
// in access order, including a push descending through the page boundary.
fn spans(base: u32, size: u32, offset: u32, width: u32, descending: bool) -> Result<Parts, Error> {
    let room = if descending {
        offset + 1
    } else {
        size - offset
    };
    let n = width.min(room);
    let first = if descending { room - n } else { offset };
    let rest = width - n;
    let second = if descending { size - rest } else { 0 };
    Ok((
        ByteSpan::new(base + first, n).ok_or(Error::InvalidLayout)?,
        ByteSpan::new(base + second, rest),
    ))
}

fn resolve(
    m: MemoryLocation,
    read: impl Fn(RegisterLocation) -> Option<u8>,
) -> Result<Parts, Error> {
    let index = |r| match r {
        Some(IndexRegister::X) => read(X).ok_or(Error::Unresolved),
        Some(IndexRegister::Y) => read(Y).ok_or(Error::Unresolved),
        None => Ok(0),
    };
    let n = m.byte_len;
    match m.address {
        ZeroPage { base, index: r } if n <= 2 => {
            let low = base.wrapping_add(index(r)?);
            spans(0x2000, 256, low.into(), n, false)
        }
        Absolute { base, index: r } if n <= 2 => {
            let address = base.wrapping_add(u16::from(index(r)?));
            spans(0, 65536, address.into(), n, false)
        }
        // Hardware manual §2.1.4. Address S on a push, S+1 on a pull.
        Stack | StackPull if n <= 3 => {
            let s = read(StackPointer).ok_or(Error::Unresolved)?;
            let descending = m.address == Stack;
            let first = if descending { s } else { s.wrapping_add(1) };
            spans(0x2100, 256, first.into(), n, descending)
        }
        InterruptVector if n == 2 => spans(0, 65536, 0xfff6, n, false),
        Indirect { .. } => Err(Error::Unresolved),
        // The whole instruction needs Block::huc6280, including the
        // relative order of temporary saves, payload and restores.
        Block { .. } => Err(Error::Unsupported),
        _ => Err(Error::Unsupported),
    }
}

#[cfg(kani)]
mod proofs {
    use super::*;

    // A probe is covered exactly when a byte of the architectural
    // operation names it. Check the starting piece and disjointness too.
    fn probe((first, rest): Parts, initial: u32, address: u32, covered: bool) {
        let contains = |s: ByteSpan, x| s.first() <= x && x <= s.last();
        assert!(contains(first, initial));
        assert!(!rest.is_some_and(|s| s.overlaps(first)));
        assert_eq!(
            contains(first, address) || rest.is_some_and(|s| contains(s, address)),
            covered
        );
    }

    #[kani::proof]
    fn stack_coverage() {
        let s: u8 = kani::any();
        let push: bool = kani::any();
        let width = u32::from(kani::any::<u8>() % 3) + 1;
        let m = MemoryLocation {
            address: if push { Stack } else { StackPull },
            byte_len: width,
        };
        let read = |r| (r == StackPointer).then_some(s);
        let actual = resolve(m, read).unwrap();
        let address = |i: u32| {
            let delta = if push { 256 - i } else { 1 + i };
            0x2100 + (u32::from(s) + delta) % 256
        };
        let p: u32 = kani::any();
        let covered =
            p == address(0) || (width > 1 && p == address(1)) || (width > 2 && p == address(2));
        probe(actual, address(0), p, covered);
    }

    #[kani::proof]
    fn indexed_coverage() {
        let base: u16 = kani::any();
        let x: Option<u8> = kani::any();
        let y: Option<u8> = kani::any();
        let index: Option<IndexRegister> = match kani::any::<u8>() % 3 {
            1 => Some(IndexRegister::X),
            2 => Some(IndexRegister::Y),
            _ => None,
        };
        let zp: bool = kani::any();
        let pointer: bool = kani::any();
        let m = MemoryLocation {
            address: if zp {
                ZeroPage {
                    base: base as u8,
                    index,
                }
            } else {
                Absolute { base, index }
            },
            byte_len: if pointer { 2 } else { 1 },
        };
        let result = resolve(m, |r| match r {
            X => x,
            Y => y,
            StackPointer | RegisterLocation::Accumulator => None,
        });
        let delta = match index {
            None => Some(0),
            Some(IndexRegister::X) => x,
            Some(IndexRegister::Y) => y,
        };
        let Some(d) = delta else {
            assert_eq!(result, Err(Error::Unresolved));
            return;
        };
        let at = |i: u32| {
            let n = u32::from(base) + u32::from(d) + i;
            if zp { 0x2000 + n % 256 } else { n % 65536 }
        };
        let p: u32 = kani::any();
        probe(
            result.unwrap(),
            at(0),
            p,
            p == at(0) || (pointer && p == at(1)),
        );
    }

    // A TAM write is selected by the digit at the MPR's position.
    // Only a single set digit permits TMA in the documented profile.
    #[kani::proof]
    fn page_register_selection() {
        use crate::RegisterProfile;
        use ::huc6280::{
            AnalysisPoint, Instruction, Operand::Byte, RegisterLocation::Accumulator, TState,
        };
        use Location::{MemoryPageRegister as Mpr, Register};
        let mask: u8 = kani::any();
        let k = kani::any::<u8>() % 8;
        let a: Option<u8> = kani::any();
        let at = AnalysisPoint::new(0, TState::Clear);
        let tam = Instruction::from_opcode(0x53, Byte(mask)).unwrap();
        let tma = Instruction::from_opcode(0x43, Byte(mask)).unwrap();
        let acc = Register(Accumulator);
        let weight = [1, 2, 4, 8, 16, 32, 64, 128][k as usize];
        let write = HuC6280::constant(&tam, &at, &Mpr(k), |r| {
            if *r == acc { a.map(u32::from) } else { None }
        });
        let read = HuC6280::constant(&tma, &at, &acc, |r| {
            if *r == Mpr(k) { a.map(u32::from) } else { None }
        });
        assert_eq!(
            write,
            if (mask / weight) % 2 == 1 {
                a.map(u32::from)
            } else {
                None
            }
        );
        assert_eq!(
            read,
            if mask == weight {
                a.map(u32::from)
            } else {
                None
            }
        );
    }
}
