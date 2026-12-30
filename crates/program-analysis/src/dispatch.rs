//! Check PSX, SuperH and MC68000 tables and Z80 routes without adding
//! edges to ordinary control flow. Supply typed code and immutable bytes
//! separately. Closed dispatch checks also verify the selected functions.

#[cfg(any(feature = "psx-r3000a", feature = "sh2", feature = "sh4"))]
pub use crate::calls::arms::{Arm, ArmContract, ArmError, VerifiedArms};

#[cfg(feature = "sh2")]
mod choice;
#[cfg(feature = "m68000")]
mod mc68000;
#[cfg(feature = "psx-r3000a")]
mod paths;
#[cfg(any(feature = "sh2", feature = "sh4"))]
mod superh;
#[cfg(feature = "sh2")]
pub use superh::verify_sh2_calls;
#[cfg(feature = "sh4")]
pub use superh::verify_sh4_calls;
#[cfg(any(feature = "sh2", feature = "sh4"))]
pub use superh::{SuperhCalls, SuperhError, SuperhTable};
#[cfg(feature = "z80")]
mod z80;
#[cfg(feature = "sh2")]
pub use choice::{Sh2ChoiceError, Sh2LongwordChoice};
#[cfg(feature = "m68000")]
pub use mc68000::{
    M68000Dispatch, M68000DispatchContract, M68000DispatchError, M68000Routine, M68000TableError,
    M68000WordTable,
};
#[cfg(feature = "psx-r3000a")]
pub use paths::{PsxCallError, PsxCalls, PsxPathContract, PsxPathError, PsxPaths, PsxTable};
#[cfg(feature = "z80")]
pub use z80::{Z80ByteRoutes, Z80RouteError, Z80RouteExit};

#[cfg(feature = "psx-r3000a")]
use crate::{ByteSpan, RegisterProfile, verify_value_paths_with_inputs};
#[cfg(feature = "psx-r3000a")]
use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A as Cpu, Register as R};
#[cfg(feature = "psx-r3000a")]
use typed_isa_core::{FlowGraph, PathAction};

/// A local mapping from the value at the unsigned comparison to the
/// destination reached after the appropriate branch or jump slot.
#[derive(Debug, PartialEq, Eq)]
#[cfg(feature = "psx-r3000a")]
pub struct Dispatch {
    selector: R,
    jump: u32,
    cases: Vec<u32>,
    fallback: u32,
}

#[cfg(feature = "psx-r3000a")]
impl Dispatch {
    /// Register sampled by the comparison, before any address arithmetic.
    pub fn selector(&self) -> R {
        self.selector
    }

    /// Address of the non-linking JR, before its slot.
    pub fn jump(&self) -> u32 {
        self.jump
    }

    /// Destinations in selector order, including repeated destinations.
    pub fn cases(&self) -> &[u32] {
        &self.cases
    }

    /// Direct branch target for any selector outside the table.
    pub fn fallback(&self) -> u32 {
        self.fallback
    }

    /// Destination for any unsigned selector, including out-of-range inputs.
    pub fn destination(&self, value: u32) -> u32 {
        usize::try_from(value)
            .ok()
            .and_then(|i| self.cases.get(i))
            .copied()
            .unwrap_or(self.fallback)
    }
}

/// Failure to establish the dispatch mapping.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[cfg(feature = "psx-r3000a")]
pub enum Error {
    /// Invalid extent, alignment, row count or overlap.
    #[error("invalid dispatch or table placement")]
    Placement,
    /// The limit, branch, selector or default is invalid.
    #[error("invalid unsigned dispatch guard")]
    Guard,
    /// The inventory does not describe the required straight-line path.
    #[error("invalid dispatch instruction or slot at {0:#010x}")]
    Instruction(u32),
    /// The load address, load delay or target register was not established.
    #[error("unproved dispatch load or jump for selector {0}")]
    Path(u32),
    /// An actual table word is invalid or disagrees with this row.
    #[error("invalid dispatch destination {target:#010x} for selector {index}")]
    Destination {
        /// Zero-based row.
        index: u32,
        /// Absolute address read from the table.
        target: u32,
    },
}

#[cfg(feature = "psx-r3000a")]
fn unsigned_guard(selector: R, flag: R, limit: i16, a: R, b: R) -> bool {
    limit > 0
        && selector != flag
        && selector != R::ZERO
        && flag != R::ZERO
        && ((a == flag && b == R::ZERO) || (b == flag && a == R::ZERO))
}

/// Check a contiguous SLTIU, BEQ-to-default, slot, address calculation,
/// LW, load delay, JR and slot. Supply exactly the little-endian table
/// bytes at `base` and the expected absolute destination of each row.
/// A target cannot enter this sequence or the supplied table.
///
/// Enter at the comparison with no pending load. An aligned SW through
/// SP in the branch slot is allowed under the caller's stack-placement
/// obligation. Assume normal completion and immutable table bytes,
/// including through aliases. The consumer checks these conditions,
/// alternate entries and the code at each destination. The returned
/// mapping alone proves no call, return or whole-function property.
///
/// ```
/// use program_analysis::dispatch::verify_psx;
/// use psx_r3000a::{Instruction as I, Register as R};
///
/// let code = [
///     (0, I::Sltiu { rt: R::T0, rs: R::A0, immediate: 2 }),
///     (4, I::Beq { rs: R::T0, rt: R::ZERO, target: 0x80 }),
///     (8, I::Sll { rd: R::T0, rt: R::A0, shift: 2 }),
///     (12, I::Lw { rt: R::T1, base: R::T0, offset: 0x100 }),
///     (16, I::nop()),
///     (20, I::Jr { rs: R::T1 }),
///     (24, I::nop()),
/// ];
/// let bytes = [0x40, 0, 0, 0, 0x60, 0, 0, 0];
/// let table = verify_psx(&code, 0x100, &bytes, &[0x40, 0x60], 0x80)?;
/// assert_eq!(table.destination(1), 0x60);
/// assert_eq!(table.destination(2), table.fallback());
/// assert!(verify_psx(&code, 0x100, &bytes, &[0x60, 0x40], 0x80).is_err());
/// # Ok::<(), program_analysis::dispatch::Error>(())
/// ```
#[cfg(feature = "psx-r3000a")]
pub fn verify_psx(
    code: &[(u32, I)],
    base: u32,
    bytes: &[u8],
    expected: &[u32],
    fallback: u32,
) -> Result<Dispatch, Error> {
    let [
        (start, I::Sltiu { rs, rt, immediate }),
        (
            branch,
            I::Beq {
                rs: a,
                rt: b,
                target,
            },
        ),
        path @ ..,
    ] = code
    else {
        return Err(Error::Guard);
    };
    let (selector, flag) = (*rs, *rt);
    if !unsigned_guard(selector, flag, *immediate, *a, *b) || *target != fallback {
        return Err(Error::Guard);
    }
    let count = *immediate as u32;
    let text = u32::try_from(code.len())
        .ok()
        .and_then(|n| n.checked_mul(4))
        .and_then(|len| ByteSpan::new(*start, len))
        .ok_or(Error::Placement)?;
    let data = ByteSpan::new(base, count * 4).ok_or(Error::Placement)?;
    let destination = |p: u32| {
        p.is_multiple_of(4)
            && !(text.first()..=text.last()).contains(&p)
            && !(data.first()..=data.last()).contains(&p)
    };
    if !base.is_multiple_of(4)
        || !start.is_multiple_of(4)
        || text.overlaps(data)
        || !destination(fallback)
        || bytes.len() != count as usize * 4
        || expected.len() != count as usize
        || code
            .windows(2)
            .any(|w| w[0].0.checked_add(4) != Some(w[1].0))
    {
        return Err(Error::Placement);
    }
    for (pc, op) in code {
        psx_r3000a::encode_word(op, *pc).map_err(|_| Error::Instruction(*pc))?;
    }
    // The guard has a mandatory slot and exactly one outside arm.
    let graph = FlowGraph::<Cpu>::propagate_with_slots(code, *start, Cpu::slot)
        .map_err(|_| Error::Instruction(*branch))?;
    if graph.slot_owner(2) != Some(1)
        || graph.external_successors(2) != Some(&[fallback][..])
        || graph.successors(2) != Some(&[3][..])
        || graph.input_index(3) != Some(3)
    {
        return Err(Error::Guard);
    }
    let Lookup {
        jump,
        pointer,
        read,
        address,
        offset,
    } = inspect_lookup(path, *branch)?;
    // SLTIU has just produced one on the fallthrough. Starting at the
    // guard slot includes its effects, even if it reuses the flag.
    let gprs = (0..32).map(|r| Gpr(R::new(r).unwrap())).collect::<Vec<_>>();
    let mut cases = Vec::with_capacity(count as usize);
    for (i, word) in bytes.as_chunks::<4>().0.iter().enumerate() {
        let index = i as u32;
        let target = u32::from_le_bytes(*word);
        if target != expected[i] || !destination(target) {
            return Err(Error::Destination { index, target });
        }
        let inputs = [(Gpr(selector), index), (Gpr(flag), 1)];
        verify_value_paths_with_inputs::<Cpu, _, _>(
            path,
            path[0].0,
            &gprs,
            &inputs,
            (),
            |step, _, before, _| {
                if step.index == read {
                    let actual = before
                        .get(&Gpr(address))
                        .constant()
                        .map(|n| n.wrapping_add_signed(i32::from(offset)));
                    if actual != Some(base + 4 * index) {
                        return Err(());
                    }
                } else if step.index > read
                    && *step.point < jump
                    && step.semantics.may_write::<Cpu>(&Gpr(pointer))
                {
                    return Err(());
                }
                Ok(if step.slot_owner.is_some() {
                    PathAction::Exit
                } else {
                    PathAction::Continue
                })
            },
        )
        .map_err(|_| Error::Path(index))?;
        cases.push(target);
    }
    Ok(Dispatch {
        selector,
        jump,
        cases,
        fallback,
    })
}

#[cfg(feature = "psx-r3000a")]
struct Lookup {
    jump: u32,
    pointer: R,
    read: usize,
    address: R,
    offset: i16,
}

// Only the branch slot can store. A single load feeds the final JR.
#[cfg(feature = "psx-r3000a")]
fn inspect_lookup(path: &[(u32, I)], branch: u32) -> Result<Lookup, Error> {
    let [.., (jump, I::Jr { rs: pointer }), _] = path else {
        return Err(Error::Instruction(branch));
    };
    if matches!(*pointer, R::ZERO | R::RA) || path.len() < 5 {
        return Err(Error::Instruction(*jump));
    }
    let mut load = None;
    for (i, (pc, op)) in path.iter().enumerate() {
        match *op {
            I::Lw { rt, base, offset } if i != 0 && rt == *pointer && load.is_none() => {
                load = Some((i, base, offset));
            }
            I::Sw {
                base: R::SP,
                offset,
                ..
            } if i == 0 && offset % 4 == 0 => {}
            I::Lui { .. } | I::Addu { .. } | I::Addiu { .. } | I::Ori { .. } | I::Sll { .. } => {}
            I::Jr { .. } if *pc == *jump => {}
            _ => return Err(Error::Instruction(*pc)),
        }
    }
    let (read, address, offset) = load.ok_or(Error::Instruction(*jump))?;
    if read + 3 >= path.len() {
        return Err(Error::Instruction(path[read].0));
    }
    Ok(Lookup {
        jump: *jump,
        pointer: *pointer,
        read,
        address,
        offset,
    })
}

#[cfg(kani)]
mod proofs;
