//! MOVEM on MC68000, Motorola M68000PRM pp. 4-128–130.
//! Architectural register transfers on normal completion. A longword is
//! one operand here, independent of the number or order of bus cycles.

use crate::{
    ByteSpan, RegisterAnalysis,
    alignment::{Error, mc68000::layout},
    bounds::StridedSpan,
    profiles::m68000::data,
};
use ::m68000::{
    AddressRegister, AddressRegisterLocation as Bank, AddressSize, AnalysisPoint, DataRegister,
    Instruction as I, Location as L, Mc68000, MemoryAddress as M, MemoryLocation, Register,
    RegisterMask,
};
use typed_isa_core::{AccessKind, LocationAccess, StaticSemantics};

/// The value moved by one MOVEM transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Value {
    /// Incoming register contents, truncated for a word store. The
    /// original value is used even for a predecrement base on MC68000.
    /// An unknown source value can still have a known destination.
    Store(Option<u32>),
    /// Load all 32 bits from memory.
    Load,
    /// Sign-extend a memory word into the entire register.
    SignExtend,
    /// Read memory, then keep the final postincrement address in the base.
    Discard,
}

impl Value {
    /// Compute the register value contributed by a supplied memory datum.
    /// A store or a discarded read contributes no loaded register value.
    pub fn loaded(self, datum: u32) -> Option<u32> {
        match self {
            Self::Load => Some(datum),
            Self::SignExtend => Some(datum as i16 as i32 as u32),
            Self::Store(_) | Self::Discard => None,
        }
    }
}

/// One register in the list and the memory it transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Transfer {
    /// The register view read or written, including the selected A7
    /// bank or its explicit unknown. MOVEM.W loads write the full register.
    pub register: L,
    /// Inclusive logical bytes. A rejected block propagates its error to
    /// every member, including those individually inside the bus window.
    pub bytes: Result<ByteSpan, Error>,
    /// Source or destination treatment of these bytes.
    pub value: Value,
}

/// Address-register write-back on normal completion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Update {
    /// Physical base, or unresolved active A7.
    pub register: Bank,
    /// Total change in bytes, negative for predecrement and positive for postincrement.
    pub delta: i32,
    /// Final 32-bit logical address when the initial base is known.
    /// This wrapping arithmetic says nothing about validity of the span.
    pub after: Option<u32>,
}

/// MOVEM as an aggregate operand and its ordered register transfers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Movem {
    /// Original symbolic memory operand, direction and occurrence.
    pub source: LocationAccess<L>,
    /// Width of each selected operand.
    pub size: AddressSize,
    /// Same aggregate validity as [RegisterAnalysis::memory_operands].
    /// An empty mask keeps `Err(Error::Unsupported)` and has no transfers.
    pub bytes: Result<ByteSpan, Error>,
    /// Execution order. Predecrement visits high addresses first.
    pub transfers: Vec<Transfer>,
    /// Present for a nonempty predecrement or postincrement only.
    pub update: Option<Update>,
}

// RegisterMask already uses ordinary D0..A7 bit numbers after decoding.
// Each lower selected bit occupies one slot at a lower address, even
// when stores visit the slots in the opposite order.
fn slot(mask: RegisterMask, pre: bool, i: u8) -> Option<(Register, u32)> {
    let r = if pre { 15 - i } else { i };
    let bit = 1u16 << r;
    if mask.bits() & bit == 0 {
        return None;
    }
    let register = if r < 8 {
        Register::Data(DataRegister::ALL[r as usize])
    } else {
        Register::Address(AddressRegister::ALL[(r - 8) as usize])
    };
    Some((register, (mask.bits() & (bit - 1)).count_ones()))
}

pub(crate) fn slots(mask: RegisterMask, pre: bool) -> impl Iterator<Item = (Register, u32)> {
    (0..16).filter_map(move |i| slot(mask, pre, i))
}

fn update(memory: MemoryLocation, read: impl Fn(L) -> Option<u32>) -> Option<Update> {
    let bytes = i32::from(memory.element_count) * i32::from(memory.element_byte_len);
    if bytes == 0 {
        return None;
    }
    let (register, delta) = match memory.address {
        M::Predecrement(r) => (r, -bytes),
        M::Postincrement(r) => (r, bytes),
        _ => return None,
    };
    Some(Update {
        register,
        delta,
        after: read(L::AddressRegister(register)).map(|v| v.wrapping_add_signed(delta)),
    })
}

fn member(
    at: AnalysisPoint,
    (r, index): (Register, u32),
    memory: MemoryLocation,
    kind: AccessKind,
    spans: Result<StridedSpan, Error>,
    read: impl Fn(L) -> Option<u32>,
) -> Transfer {
    let width = memory.element_byte_len;
    let register = match r {
        Register::Data(register) => L::DataRegister {
            register,
            byte_len: if kind == AccessKind::Read { 4 } else { width },
        },
        Register::Address(r) => L::AddressRegister(at.address_register(r)),
    };
    let value = match kind {
        AccessKind::Write => Value::Store(match r {
            Register::Data(d) => data(d, width, |l| read(*l)),
            Register::Address(_) => read(register).map(|x| if width == 2 { x & 0xffff } else { x }),
        }),
        AccessKind::Read => match memory.address {
            M::Postincrement(base) if register == L::AddressRegister(base) => Value::Discard,
            _ if width == 2 => Value::SignExtend,
            _ => Value::Load,
        },
    };
    Transfer {
        register,
        bytes: spans.and_then(|s| s.element(index).ok_or(Error::InvalidLayout)),
        value,
    }
}

fn resolve(
    op: &I,
    at: AnalysisPoint,
    accesses: &[LocationAccess<L>],
    read: impl Fn(L) -> Option<u32>,
) -> Option<Movem> {
    let I::MoveMultiple {
        size, registers, ..
    } = *op
    else {
        return None;
    };
    let (source, memory) = accesses.iter().find_map(|a| match a.location {
        L::Memory(m) => Some((a, m)),
        _ => None,
    })?;
    let incoming = |l| match l {
        L::AddressRegister(Bank::ActiveStackPointerUnknown) => None,
        _ => read(l),
    };
    let spans = layout(at, memory, incoming);
    let pre = matches!(memory.address, M::Predecrement(_));
    let transfers = slots(registers, pre)
        .map(|slot| member(at, slot, memory, source.kind, spans, incoming))
        .collect();
    Some(Movem {
        source: source.clone(),
        size,
        bytes: spans.map(|s| s.extent()),
        transfers,
        update: update(memory, incoming),
    })
}

/// Expand a placed MOVEM. Supply consistent incoming register values
/// for every query. A word source may use a word or longword view.
/// An unresolved A7 selector is never passed to the callback. Unsupported
/// instructions fail here, while unresolved or invalid spans remain
/// visible on [Movem::bytes].
pub fn movem(op: &I, at: AnalysisPoint, read: impl Fn(L) -> Option<u32>) -> Result<Movem, Error> {
    let facts = Mc68000::semantics(op, &at).map_err(|_| Error::Instruction)?;
    resolve(op, at, &facts.location_accesses, read).ok_or(Error::Unsupported)
}

impl RegisterAnalysis<Mc68000> {
    /// Expand the MOVEM at a reachable graph index using incoming
    /// constants. Returns `None` for other instructions or an absent index.
    pub fn movem(&self, index: usize) -> Option<Movem> {
        let item = self.graph().facts().instructions().get(index)?;
        resolve(
            self.retained_instruction(index)?,
            item.point,
            &item.semantics.location_accesses,
            |l| self.before(index, &l)?.constant,
        )
    }
}

#[cfg(kani)]
mod proofs;
