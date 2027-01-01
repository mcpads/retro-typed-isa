//! Verify the selector and bind logical case addresses before following
//! any of the destination bodies.
use super::{Demand, Error, M68000WordTable, demand, storage};
use crate::ByteSpan;
use m68000::{
    AddressRegister, AnalysisPoint, CodeLocation, EffectiveAddress as Ea, Instruction as I,
    Mc68000, PrivilegeMode, Register, RegisterMask,
};
use typed_isa_core::InlineEncode;

/// A local indexed load and JMP. Logical targets keep all 32 bits.
/// The caller owns destination code, storage mappings and continuations.
#[derive(Debug)]
pub struct M68000Prefix {
    jump: CodeLocation,
    code_bus: ByteSpan,
    table_bus: ByteSpan,
    cases: Vec<u32>,
    pub(super) demand: Demand,
}

impl M68000Prefix {
    /// Logical PC of JMP (Am).
    pub fn jump(&self) -> CodeLocation {
        self.jump
    }
    /// Selector code, including JMP, on the 24-bit bus.
    pub fn code_bus(&self) -> ByteSpan {
        self.code_bus
    }
    /// Every checked table byte on the 24-bit bus.
    pub fn table_bus(&self) -> ByteSpan {
        self.table_bus
    }
    /// Logical targets in ID order, including repeated destinations.
    pub fn cases(&self) -> &[u32] {
        &self.cases
    }
    /// Logical target for one ID. IDs outside the declared domain have no route.
    pub fn destination(&self, id: u32) -> Option<u32> {
        self.cases.get(usize::try_from(id).ok()?).copied()
    }
    /// Incoming registers needed by the selector and the supplied live set
    /// at the destination. A word write cannot kill the original high word.
    pub fn live_in(&self, at_destination: RegisterMask) -> RegisterMask {
        self.demand.live_in(at_destination)
    }
}

impl M68000WordTable {
    /// Prove only the four-instruction selector, immutable big-endian
    /// table contents and JMP through the loaded register. Supply an active
    /// stack bank and the exact ordered targets. Each target must be even.
    /// The caller establishes the incoming low-word bound, valid installation,
    /// placement, physical separation, permissions and all target behavior.
    pub fn verify_prefix(
        self,
        code: &[(CodeLocation, I)],
        bytes: &[u8],
        expected: &[u32],
        privilege: PrivilegeMode,
    ) -> Result<M68000Prefix, Error> {
        self.bind(code, bytes, expected, privilege, &[])
    }

    pub(super) fn bind(
        self,
        code: &[(CodeLocation, I)],
        bytes: &[u8],
        expected: &[u32],
        privilege: PrivilegeMode,
        preserves: &[Register],
    ) -> Result<M68000Prefix, Error> {
        let layout = self.check_layout()?;
        let words = layout.records::<4>(bytes).map_err(|_| Error::Length)?;
        if words.len() != expected.len() {
            return Err(Error::Length);
        }
        let jump = I::Jump {
            target: Ea::AddressIndirect(self.destination),
        };
        let [first, _, _, (pc, op)] = code else {
            return Err(Error::Selector);
        };
        if *op != jump || privilege == PrivilegeMode::Unknown {
            return Err(Error::Selector);
        }
        let analysis = self.analyze(code, privilege)?;
        let graph = analysis.graph();
        if graph.input_index(3) != Some(3) {
            return Err(Error::Selector);
        }
        // Check the entire extent, including wrap between opcodes.
        let width =
            Mc68000::with_encoded(op, pc, |b| b.len() as u32).map_err(|_| Error::Selector)?;
        let length = pc
            .logical_address()
            .checked_sub(first.0.logical_address())
            .and_then(|offset| offset.checked_add(width))
            .ok_or(Error::Selector)?;
        let code_bus = storage::bus(first.0, length).ok_or(Error::Selector)?;
        let table_bus =
            storage::bus(CodeLocation::new(self.table), self.entries * 4).ok_or(Error::Selector)?;

        let entry = AnalysisPoint::new(first.0, privilege);
        let mut required = RegisterMask::EMPTY;
        for &r in preserves {
            if required.contains(r)
                || r == Register::Address(AddressRegister::A7)
                || graph.facts().may_write::<Mc68000>(&demand::whole(entry, r))
            {
                return Err(Error::Preserve(r));
            }
            required.insert(r);
        }
        let mut cases = Vec::with_capacity(words.len());
        for (i, ((_, &word), &target)) in words.zip(expected).enumerate() {
            let actual = u32::from_be_bytes(word);
            let id = i as u32;
            if actual != target {
                return Err(Error::Destination {
                    id,
                    actual,
                    expected: target,
                });
            }
            if target & 1 != 0 {
                return Err(Error::Target { id, target });
            }
            cases.push(target);
        }
        Ok(M68000Prefix {
            jump: *pc,
            code_bus,
            table_bus,
            demand: demand::selector(graph),
            cases,
        })
    }
}
