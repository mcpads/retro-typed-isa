use crate::{RegisterAnalysis, RegisterProfile, alignment, bounds::Table};
use m68000::{
    AddressRegister, AddressSize, AnalysisPoint, CodeLocation, DataRegister,
    EffectiveAddress as Ea, IndexRegister, IndexSize, Instruction as I, Location as L, Mc68000,
    OperandSize, PrivilegeMode, Register, ShiftCount, ShiftDirection, ShiftOperation,
};
use typed_isa_core::{AccessKind, AccessOccurrence, InlineEncode};

mod calls;
pub use calls::{
    M68000Dispatch, M68000DispatchContract, M68000DispatchError, M68000Prefix, M68000Routine,
};

/// A consecutive longword table selected by an unsigned ID in the low
/// word of a data register. The address and entry count come from the
/// independent data layout, never from the instruction's shift count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct M68000WordTable {
    /// Register holding the incoming ID.
    pub index: DataRegister,
    /// Scratch address register used for the table base.
    pub base: AddressRegister,
    /// Register that receives the loaded longword.
    pub destination: AddressRegister,
    /// First table slot in the caller's logical address space.
    pub table: u32,
    /// Number of valid IDs, starting from zero.
    pub entries: u32,
}

/// A failure to prove the requested MC68000 table lookup.
#[derive(Debug, Clone, Copy, thiserror::Error, PartialEq, Eq)]
pub enum M68000TableError {
    /// Invalid code, exceptional register choice, or unsupported data flow.
    #[error("expected a contiguous MC68000 word shift, base and indexed MOVEA.L")]
    Sequence,
    /// Empty, misaligned, wrapping, or unrepresentable table.
    #[error("invalid MC68000 longword table at {table:#010x} with {entries} entries")]
    Layout {
        /// Declared start address.
        table: u32,
        /// Declared number of entries.
        entries: u32,
    },
    /// No aligned data address could be established.
    #[error("MC68000 load at {pc:#010x}, ID {id}: {source}")]
    Access {
        /// Logical PC of the load.
        pc: u32,
        /// First failing ID.
        id: u32,
        /// Reason the operand could not be checked.
        source: alignment::Error,
    },
    /// An aligned load addresses the wrong table slot.
    #[error("MC68000 load at {pc:#010x}, ID {id}: expected {expected:#010x}, got {actual:#010x}")]
    Slot {
        /// Logical PC of the load.
        pc: u32,
        /// First failing ID.
        id: u32,
        /// Required logical address.
        expected: u32,
        /// Address derived from the instructions.
        actual: u32,
    },
}

impl M68000WordTable {
    fn check_layout(self) -> Result<Table, M68000TableError> {
        use M68000TableError::Layout;
        let layout = Layout {
            table: self.table,
            entries: self.entries,
        };
        if !(1..=8192).contains(&self.entries) || self.table & 1 != 0 {
            return Err(layout);
        }
        let table = Table::new(self.table, self.entries, 4).map_err(|_| layout)?;
        if table.bytes().first() >> 24 != table.bytes().last() >> 24 {
            return Err(layout);
        }
        Ok(table)
    }

    /// Check LSL.W #n,Dn and MOVEA.L #base,An (either order), then
    /// MOVEA.L d8(An,Dn.W),Am. Validate every ID with the actual shift,
    /// signed word index, displacement, width and alignment. The signed
    /// index spans at most 8192 consecutive longwords from zero. The
    /// caller owns ID admission, bus mapping, table contents and liveness.
    #[doc = concat!("\n```rust\n", include_str!("../../examples/checked_m68000_table.rs"), "\n```")]
    pub fn verify(self, code: &[(CodeLocation, I)]) -> Result<(), M68000TableError> {
        self.check_layout()?;
        if code.len() != 3 {
            return Err(M68000TableError::Sequence);
        }
        self.analyze(code, PrivilegeMode::Unknown).map(|_| ())
    }

    // Match roles, independent of which setup instruction comes first.
    fn scale(self, code: &[(CodeLocation, I)]) -> Result<(CodeLocation, I), M68000TableError> {
        use M68000TableError::Sequence;
        let [first, second, (_, load), ..] = code else {
            return Err(Sequence);
        };
        let (scale, base) = if matches!(first.1, I::ShiftRegister { .. }) {
            (first, second)
        } else {
            (second, first)
        };
        let I::ShiftRegister {
            operation: ShiftOperation::Logical,
            direction: ShiftDirection::Left,
            size: OperandSize::Word,
            count: ShiftCount::Immediate(_),
            destination: index,
        } = scale.1
        else {
            return Err(Sequence);
        };
        let I::MoveAddress {
            size: AddressSize::Long,
            source: Ea::Immediate(_),
            destination: origin,
        } = base.1
        else {
            return Err(Sequence);
        };
        let I::MoveAddress {
            size: AddressSize::Long,
            source:
                Ea::AddressIndex {
                    register,
                    index:
                        IndexRegister {
                            register: Register::Data(r),
                            size: IndexSize::Word,
                        },
                    ..
                },
            destination,
        } = *load
        else {
            return Err(Sequence);
        };
        if index != self.index
            || r != index
            || origin != self.base
            || register != origin
            || destination != self.destination
            || [origin, destination].contains(&AddressRegister::A7)
        {
            return Err(Sequence);
        }
        Ok(*scale)
    }

    // The caller checks the shape of the optional final JMP. Resolve the
    // invariant address register and scalar load once for the entire table.
    fn analyze(
        self,
        code: &[(CodeLocation, I)],
        privilege: PrivilegeMode,
    ) -> Result<RegisterAnalysis<Mc68000>, M68000TableError> {
        use M68000TableError::*;
        let scale = self.scale(code)?;
        let entry = AnalysisPoint::new(code[0].0, privilege);
        let mut next = code[0].0.logical_address();
        for (pc, op) in &code[..3] {
            if pc.logical_address() != next {
                return Err(Sequence);
            }
            let len = Mc68000::with_encoded(op, pc, |b| b.len() as u32).map_err(|_| Sequence)?;
            next = next.checked_add(len).ok_or(Sequence)?;
        }
        let base = L::AddressRegister(entry.address_register(self.base));
        let analysis =
            RegisterAnalysis::<Mc68000>::analyze(code, entry, &[base]).map_err(|_| Sequence)?;
        let graph = analysis.graph();
        if graph.input_index(2) != Some(2) {
            return Err(Sequence);
        }
        let origin = analysis
            .before(2, &base)
            .and_then(|r| r.constant)
            .ok_or(Sequence)?;
        let step = &graph.facts().instructions()[2];
        let mut accesses = step
            .semantics
            .location_accesses
            .iter()
            .filter_map(|access| {
                let L::Memory(m) = access.location else {
                    return None;
                };
                Some((access.kind, access.occurrence, m))
            });
        let Some((AccessKind::Read, AccessOccurrence::Always, m)) = accesses.next() else {
            return Err(Sequence);
        };
        if accesses.next().is_some() || m.element_count != 1 || m.element_byte_len != 4 {
            return Err(Sequence);
        }
        // Only the low word is an input. Computing a constant for the full
        // data register would silently assume the high word was also known.
        let index = L::DataRegister {
            register: self.index,
            byte_len: 2,
        };
        let shift_at = AnalysisPoint::new(scale.0, privilege);
        let pc = code[2].0.logical_address();
        for id in 0..self.entries {
            let shifted =
                Mc68000::constant(&scale.1, &shift_at, &index, |l| (*l == index).then_some(id))
                    .ok_or(Sequence)?;
            let bytes = alignment::mc68000::layout(step.point, m, |l| {
                if l == base {
                    Some(origin)
                } else {
                    (l == index).then_some(shifted)
                }
            })
            .map_err(|source| Access { pc, id, source })?
            .extent();
            let expected = self.table + 4 * id;
            if bytes.first() != expected || bytes.last() != expected + 3 {
                return Err(Slot {
                    pc,
                    id,
                    expected,
                    actual: bytes.first(),
                });
            }
        }
        Ok(analysis)
    }
}

#[cfg(kani)]
#[kani::proof]
fn word_index_layout() {
    let table: u32 = kani::any();
    let entries: u32 = kani::any();
    let t = M68000WordTable {
        table,
        entries,
        index: DataRegister::D0,
        base: AddressRegister::A0,
        destination: AddressRegister::A1,
    };
    let count = u64::from(entries);
    let room = (1u64 << 24) - (u64::from(table) % (1 << 24));
    let fits = entries > 0 && table % 2 == 0 && 4 * count <= room && 4 * count <= 1u64 << 15;
    assert_eq!(t.check_layout().is_ok(), fits);
    let i: u32 = kani::any();
    if fits && i < entries {
        let displacement = (i.wrapping_mul(4) as i16) as i64;
        assert_eq!(displacement, 4 * i64::from(i));
        assert!(u64::from(table) + 4 * u64::from(i) + 3 <= u64::from(u32::MAX));
    }
}
