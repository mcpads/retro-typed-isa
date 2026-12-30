use crate::{ByteSpan, RegisterAnalysis, alignment};
use m68000::{
    AddressRegister, AddressSize, AnalysisPoint, CodeLocation, DataRegister,
    EffectiveAddress as Ea, IndexRegister, IndexSize, Instruction as I, Location as L, Mc68000,
    OperandSize, PrivilegeMode, Register, ShiftCount, ShiftDirection, ShiftOperation,
};
use typed_isa_core::AccessKind;

mod calls;
pub use calls::{M68000Dispatch, M68000DispatchContract, M68000DispatchError, M68000Routine};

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
    fn check_layout(self) -> Result<(), M68000TableError> {
        use M68000TableError::Layout;
        let layout = Layout {
            table: self.table,
            entries: self.entries,
        };
        if !(1..=8192).contains(&self.entries) || self.table & 1 != 0 {
            return Err(layout);
        }
        let span = ByteSpan::indexed(self.table, 0..=self.entries - 1, 4, 4).ok_or(layout)?;
        if span.first() >> 24 != span.last() >> 24 {
            return Err(layout);
        }
        Ok(())
    }

    /// Check LSL.W #n,Dn and MOVEA.L #base,An (either order), then
    /// MOVEA.L d8(An,Dn.W),Am. Validate every ID with the actual shift,
    /// signed word index, displacement, width and alignment. The signed
    /// index spans at most 8192 consecutive longwords from zero. The
    /// caller owns ID admission, bus mapping, table contents and liveness.
    #[doc = concat!("\n```rust\n", include_str!("../../examples/checked_m68000_table.rs"), "\n```")]
    pub fn verify(self, code: &[(CodeLocation, I)]) -> Result<(), M68000TableError> {
        use M68000TableError::*;
        self.check_layout()?;
        let [first, second, (load_pc, load)] = code else {
            return Err(Sequence);
        };
        let shift = |op: I| {
            matches!(op,I::ShiftRegister{
            operation:ShiftOperation::Logical,direction:ShiftDirection::Left,
            size:OperandSize::Word,count:ShiftCount::Immediate(_),destination
        } if destination==self.index)
        };
        let base = |op: I| {
            matches!(op,I::MoveAddress{
            size:AddressSize::Long,source:Ea::Immediate(_),destination
        } if destination==self.base)
        };
        if !(shift(first.1) && base(second.1) || base(first.1) && shift(second.1))
            || [self.base, self.destination].contains(&AddressRegister::A7)
            || !matches!(load,I::MoveAddress{
                size:AddressSize::Long,
                source:Ea::AddressIndex{register,index:IndexRegister{register:Register::Data(r),size:IndexSize::Word},..},
                destination
            } if *register==self.base && *r==self.index && *destination==self.destination)
        {
            return Err(Sequence);
        }
        let mut next = first.0.logical_address();
        for (pc, op) in code {
            if pc.logical_address() != next {
                return Err(Sequence);
            }
            let len = m68000::encode_bytes(op).map_err(|_| Sequence)?.len();
            next = next.checked_add(len as u32).ok_or(Sequence)?;
        }
        let entry = AnalysisPoint::new(first.0, PrivilegeMode::Unknown);
        let at = AnalysisPoint::new(*load_pc, entry.privilege);
        let index = L::DataRegister {
            register: self.index,
            byte_len: 4,
        };
        let registers = [index, L::AddressRegister(entry.address_register(self.base))];
        let pc = load_pc.logical_address();
        for id in 0..self.entries {
            let analysis = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
                code,
                entry,
                &registers,
                &[(index, id)],
            )
            .map_err(|_| Sequence)?;
            if analysis.graph().input_index(2) != Some(2) {
                return Err(Sequence);
            }
            let accesses = alignment::verify_m68000(load, at, |l| analysis.before(2, &l)?.constant)
                .map_err(|source| Access { pc, id, source })?;
            let [
                alignment::Access {
                    kind: AccessKind::Read,
                    bytes,
                },
            ] = accesses.as_slice()
            else {
                return Err(Sequence);
            };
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
        Ok(())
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
