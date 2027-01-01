//! Intel 80386 segmented data addresses. See the Programmer's Reference
//! Manual §§2.5, 5.1 and 6.3.1.2. Offsets are formed before the selected
//! cached segment base is added. The descriptor's effective byte limit
//! covers the complete operand, including its last byte.
//!
//! Generic [RegisterAnalysis::memory_operands] retains ordinary segmented
//! accesses as unresolved. Supply [Segments] to check linear addresses.
//! The caller establishes the descriptor caches, expand-up semantics,
//! permissions, stable paging and the absence of asynchronous changes.

use super::{MemoryProfile, Operand, Policy, Violation};
use crate::{ByteSpan, RegisterAnalysis, alignment::Error};
use ::i386::{
    AddressSize, AnalysisPoint, CodeLocation, CodeMode, DescriptorOperation, I386Code16,
    I386Code32, I386Profile, Immediate, Instruction, Location, MemoryWidth, Operand as O,
    Operation as Op, UnaryOperation,
};

mod guarded;
mod operands;
#[cfg(kani)]
mod proofs;

/// One expand-up segment, after descriptor granularity expansion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// Linear address corresponding to offset zero.
    pub base: u32,
    /// Largest permitted byte offset, inclusive.
    pub limit: u32,
}

impl Segment {
    fn bytes(self, offset: u32, width: u32) -> Result<ByteSpan, Error> {
        let tail = width.checked_sub(1).ok_or(Error::InvalidLayout)?;
        if offset.checked_add(tail).is_none_or(|end| end > self.limit) {
            return Err(Error::Overflow);
        }
        let first = self.base.checked_add(offset).ok_or(Error::Overflow)?;
        ByteSpan::new(first, width).ok_or(Error::Overflow)
    }
}

/// Explicit current descriptor caches. No default or flat map is implied.
/// The code profile selects CS.D. SS.B selects the independent stack width.
/// A change to the segment or address mapping invalidates this snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segments {
    /// Required visible CS selector for all reachable instructions.
    pub cs_selector: u16,
    /// Stack pointer width selected by SS.B.
    pub stack_address_size: AddressSize,
    /// Code fetches and CS-relative data.
    pub cs: Segment,
    /// Default data.
    pub ds: Segment,
    /// Stack and SS-relative data.
    pub ss: Segment,
    /// Extra segment, including string destinations.
    pub es: Segment,
    /// FS-relative data.
    pub fs: Segment,
    /// GS-relative data.
    pub gs: Segment,
}

impl Segments {
    /// Translate one placed instruction of the supplied encoded length.
    /// The instruction cannot cross the code profile's offset window.
    pub fn instruction_bytes<S: I386Profile>(
        &self,
        at: CodeLocation,
        width: u32,
    ) -> Result<ByteSpan, Error> {
        if at.selector() != self.cs_selector {
            return Err(Error::Instruction);
        }
        let mut code = self.cs;
        if S::CODE_MODE == CodeMode::Code16 {
            code.limit = code.limit.min(u16::MAX.into());
        }
        code.bytes(at.offset(), width)
    }

    fn check<S>(&self, analysis: &RegisterAnalysis<S>) -> Result<(), (usize, Error)>
    where
        S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
    {
        let graph = analysis.graph();
        for (index, item) in graph.facts().instructions().iter().enumerate() {
            let input = graph.input_index(index).expect("reachable instruction");
            let invalid = (input, Error::Instruction);
            let ins = analysis.retained_instruction(index).ok_or(invalid)?;
            if item.point.stack_address_size != self.stack_address_size {
                return Err(invalid);
            }
            let at = item.point.location;
            let len = S::with_instruction_bytes(ins, &at, <[u8]>::len).map_err(|_| invalid)?;
            let width = u32::try_from(len).map_err(|_| invalid)?;
            self.instruction_bytes::<S>(at, width)
                .map_err(|e| (input, e))?;
            if S::changes_mapping(ins) {
                return Err((input, Error::Unsupported));
            }
        }
        Ok(())
    }

    /// Check the code and descriptor assumptions over the whole reachable graph.
    /// This rejects changes even if the instruction itself has no data operand.
    pub fn validate<S>(&self, analysis: &RegisterAnalysis<S>) -> Result<(), Error>
    where
        S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
    {
        self.check(analysis).map_err(|(_, e)| e)
    }

    /// Resolve one graph index under this snapshot. The outer error
    /// reports an invalid context or index. Each operand retains its own
    /// resolution result and architectural direction and occurrence.
    pub fn operands<'a, S>(
        &self,
        analysis: &'a RegisterAnalysis<S>,
        index: usize,
    ) -> Result<Vec<Operand<'a, Location>>, Error>
    where
        S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
    {
        self.validate(analysis)?;
        self.operands_at(analysis, index).ok_or(Error::Instruction)
    }

    // Call only after checking this analysis against this snapshot.
    pub(crate) fn operands_at<'a, S>(
        &self,
        analysis: &'a RegisterAnalysis<S>,
        index: usize,
    ) -> Option<Vec<Operand<'a, Location>>>
    where
        S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
    {
        operands::inventory(analysis, index, Some(self), |l| {
            analysis.before(index, l)?.constant
        })
    }

    /// Check all reachable data operands against linear permissions.
    /// A failed [Self::validate] gives [Violation::Missing] at the offending
    /// source input. This check does not establish storage separation.
    pub fn verify_memory<S>(
        &self,
        analysis: &RegisterAnalysis<S>,
        policy: &Policy<'_>,
    ) -> Result<(), Violation>
    where
        S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
    {
        self.verify_memory_with(analysis, policy, |_, _, _| Ok(()))
    }

    pub(crate) fn verify_memory_with<S, E: From<Violation>>(
        &self,
        analysis: &RegisterAnalysis<S>,
        policy: &Policy<'_>,
        check: impl Fn(usize, usize, ByteSpan) -> Result<(), E>,
    ) -> Result<(), E>
    where
        S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
    {
        self.check(analysis)
            .map_err(|(input, _)| Violation::Missing { input })?;
        let graph = analysis.graph();
        for index in 0..graph.facts().instructions().len() {
            let input = graph.input_index(index).expect("reachable instruction");
            let ops = self
                .operands_at(analysis, index)
                .ok_or(Violation::Missing { input })?;
            policy.check_operands(input, &ops, &check)?;
        }
        Ok(())
    }
}

fn changes_mapping(ins: &Instruction) -> bool {
    use DescriptorOperation::*;
    match ins.operation() {
        Op::Move | Op::Pop => matches!(
            ins.operands().first(),
            Some(O::SegmentRegister(_) | O::ControlRegister(_))
        ),
        Op::Call | Op::Jump => ins.operands().iter().any(|op| match op {
            O::FarPointer(_) => true,
            O::Memory(m) => matches!(
                m.width(),
                MemoryWidth::FarPointerWord | MemoryWidth::FarPointerDoubleword
            ),
            _ => false,
        }),
        // The profile explicitly models exception entry (including a
        // possible CS write) for these instructions. Normal fallthrough
        // alone cannot establish a fixed segment snapshot.
        Op::AsciiAdjustAfterMultiply => {
            matches!(ins.operands(), [O::Immediate(Immediate::Byte(0))])
        }
        Op::Bound
        | Op::Unary(UnaryOperation::DivideUnsigned | UnaryOperation::DivideSigned)
        | Op::LoadPointer(_)
        | Op::ReturnFar
        | Op::Interrupt
        | Op::InterruptOnOverflow
        | Op::InterruptReturn
        | Op::LoadMachineStatusWord
        | Op::Descriptor(
            LoadGlobalDescriptorTable
            | LoadInterruptDescriptorTable
            | LoadLocalDescriptorTable
            | LoadTaskRegister,
        ) => true,
        _ => false,
    }
}

macro_rules! profile {
    ($cpu:ty) => {
        impl MemoryProfile for $cpu {
            fn changes_mapping(ins: &Instruction) -> bool {
                changes_mapping(ins)
            }

            fn operands_with<'a>(
                analysis: &'a RegisterAnalysis<Self>,
                index: usize,
                read: impl Fn(&Location) -> Option<u32> + Copy,
            ) -> Option<Vec<Operand<'a, Location>>> {
                operands::inventory(analysis, index, None, read)
            }
        }
    };
}

profile!(I386Code16);
profile!(I386Code32);
