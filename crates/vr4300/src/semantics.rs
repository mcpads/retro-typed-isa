//! Complete static meaning for the VR4300 FR=0 and FR=1 profiles.

#[cfg(kani)]
mod arrival;

use typed_isa_core::{
    AccessKind, AccessOccurrence, ByteSelection, ControlAction, ControlBoundary, ControlTarget,
    DelaySlot, DelaySlotExecution, LocationAccess, ReferenceKind, RelativeBytes, StaticReference,
    StorageRelation,
};

use crate::{
    Coprocessor, Coprocessor2ControlRegister, Coprocessor2Register, CoprocessorMemoryOperation,
    CoprocessorMemoryRegister, Cp0Operation, Cp0Register, EncodeError, FixedFormat, FloatingFormat,
    FloatingRegister, FpuControlRegister, GeneralRegister, Instruction, MemoryOperation,
    NumericFormat, SpecialRegister, StatusFr,
};

/// Placed VR4300 instruction used by static analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnalysisPoint {
    /// 64-bit virtual instruction address.
    pub location: crate::CodeLocation,
}

impl AnalysisPoint {
    /// Constructs a placed VR4300 instruction.
    pub const fn new(location: crate::CodeLocation) -> Self {
        Self { location }
    }
}

/// Runtime-derived VR4300 control destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndirectTarget {
    /// Address held in one general-purpose register.
    Register(GeneralRegister),
    /// Address recovered from CP0 exception state by ERET.
    ExceptionReturn,
    /// Processor-defined general exception vector.
    GeneralExceptionVector,
}

/// Synchronous VR4300 trap kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// SYSCALL with its code field.
    SystemCall(u32),
    /// BREAK with its code field.
    Breakpoint(u32),
    /// Conditional integer trap.
    IntegerTrap,
}

/// One physical FPU register byte range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FloatingStorage {
    /// Byte offset in the profile-selected physical FPU register file.
    pub byte_offset: u16,
    /// Referenced byte count. Writes include all bytes made undefined
    /// by the instruction, even when the input has fewer bits.
    pub byte_len: u8,
}

/// One FPU control/status subfield.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FpuState {
    /// Rounding-mode field.
    RoundingMode,
    /// Cause, flag, and enable state changed by arithmetic exceptions.
    ExceptionState,
    /// Condition bit consumed by BC1 and written by compare instructions.
    Condition,
}

/// Stable processor state not represented by an explicit operand register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImplicitState {
    /// HI multiply/divide result register.
    Hi,
    /// LO multiply/divide result register.
    Lo,
    /// LLbit, distinct from the diagnostic CP0 LLAddr register.
    LoadLinkedReservation,
    /// Translation lookaside buffer contents.
    Tlb,
    /// Cache state selected by a CACHE operation.
    Cache(u8),
    /// Ordering effect established by SYNC.
    MemoryOrdering,
}

/// Symbolic effective address of one data access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemoryAddress {
    /// Base general-purpose register.
    pub base: GeneralRegister,
    /// Signed byte displacement.
    pub offset: i16,
}

/// Width and merge rule of one memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryWidth {
    /// Fixed contiguous byte count.
    Known(u8),
    /// Unaligned left/right merge into a register of this byte width.
    Merge(u8),
}

/// Symbolic VR4300 memory storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemoryLocation {
    /// Effective-address rule.
    pub address: MemoryAddress,
    /// Transfer width or merge rule.
    pub width: MemoryWidth,
    /// Which bytes of the containing block are transferred, in address order.
    pub selection: ByteSelection,
}

impl MemoryLocation {
    fn bytes(self) -> RelativeBytes {
        RelativeBytes {
            displacement: self.address.offset,
            width: width_bytes(self.width),
            selection: self.selection,
        }
    }

    /// Resolve the transferred bytes given a base value. Register zero
    /// ignores the supplied value. Invalid block dimensions return None.
    pub fn resolve(self, base_value: u64) -> Option<Reference> {
        let base = if self.address.base == GeneralRegister::ZERO {
            0
        } else {
            base_value
        };
        let range = self.bytes().offsets(base as u8)?;
        Some(Reference::Memory {
            address: base.wrapping_add_signed(i64::from(range.start)),
            byte_len: range.len() as u8,
        })
    }

    fn relation(self, other: Self) -> StorageRelation {
        if self.address.base != other.address.base {
            return StorageRelation::Unknown;
        }
        self.bytes().relation(
            other.bytes(),
            (self.address.base == GeneralRegister::ZERO).then_some(0),
        )
    }
}

/// VR4300 architectural storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// One 64-bit general-purpose register.
    GeneralRegister(GeneralRegister),
    /// Profile-resolved physical FPU storage range.
    Floating(FloatingStorage),
    /// One CP0 register.
    Cp0(Cp0Register),
    /// One FPU control register.
    FpuControl(FpuControlRegister),
    /// One FPU control/status subfield.
    FpuState(FpuState),
    /// One CP2 general register.
    Coprocessor2(Coprocessor2Register),
    /// One CP2 control register.
    Coprocessor2Control(Coprocessor2ControlRegister),
    /// Stable implicit processor state.
    Implicit(ImplicitState),
    /// Symbolic memory storage.
    Memory(MemoryLocation),
}

/// Statically resolved VR4300 address reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Memory range whose base is the constant-zero register.
    Memory {
        /// First referenced virtual byte address.
        address: u64,
        /// Number of bytes actually transferred.
        byte_len: u8,
    },
    /// Statically formed address without a claimed data transfer.
    Address(u64),
}

/// Failure to form sound VR4300 static facts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SemanticError {
    /// Two individually encodable instructions violate a delay-slot rule.
    #[error("illegal {slot:?} slot for {transfer:?} at {location:#x}")]
    IllegalDelaySlot {
        /// Address of the instruction in the slot.
        location: crate::CodeLocation,
        /// Jump or branch owning this slot.
        transfer: crate::InstructionForm,
        /// Prohibited instruction at the next word.
        slot: crate::InstructionForm,
    },
    /// DMFC0 and DMTC0 have no defined transfer for a 32-bit CP0 register.
    #[error("undefined VR4300 doubleword transfer to or from 32-bit CP0 register {register:?}")]
    UndefinedCp0Doubleword {
        /// Register selected by the rd field.
        register: Cp0Register,
    },
    /// A link would overwrite the register supplying the jump or branch input.
    #[error("link and source registers coincide at {register:?}")]
    AliasedLink {
        /// Register selected for both operands.
        register: GeneralRegister,
    },
    /// The typed instruction is not encodable in the selected Status.FR profile.
    #[error(transparent)]
    Encode(#[from] EncodeError),
}

/// Shared control-flow result specialized with VR4300 vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<AnalysisPoint, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with VR4300 vocabulary.
pub type InstructionSemantics = typed_isa_core::InstructionSemantics<
    AnalysisPoint,
    IndirectTarget,
    Boundary,
    Location,
    Reference,
>;

// Status.FR selects the FPU decode profile. A general Status write
// invalidates that choice both in ordinary flow and in a taken slot.
pub(crate) fn writes_status(accesses: &[LocationAccess<Location>]) -> bool {
    accesses.iter().any(|access| {
        access.kind == AccessKind::Write && access.location == Location::Cp0(Cp0Register::Status)
    })
}

// NEC U10504EJ7V0UM00 pp. 419–420. A 64-bit layout in Figures 5-10,
// 6-1, 6-2, 6-8, 6-10 or 6-13 is independent of both Status.FR and
// the number of useful bits. Keep undefined combinations decodable.
fn validate_cp0_width(instruction: &Instruction) -> Result<(), SemanticError> {
    use Cp0Register::*;
    let register = match *instruction {
        Instruction::MoveFromCp0 {
            doubleword: true,
            source,
            ..
        } => source,
        Instruction::MoveToCp0 {
            doubleword: true,
            destination,
            ..
        } => destination,
        _ => return Ok(()),
    };
    match register {
        EntryLo0
        | EntryLo1
        | Context
        | BadVirtualAddress
        | EntryHi
        | ExceptionProgramCounter
        | ExtendedContext
        | ErrorExceptionProgramCounter => Ok(()),
        _ => Err(SemanticError::UndefinedCp0Doubleword { register }),
    }
}

pub(crate) fn semantics(
    instruction: &Instruction,
    at: AnalysisPoint,
    status_fr: StatusFr,
) -> Result<InstructionSemantics, SemanticError> {
    crate::encode_word(instruction, at.location, status_fr)?;
    validate_cp0_width(instruction)?;
    if let Instruction::JumpRegister {
        link: Some(rd),
        target,
    } = *instruction
        && rd == target
    {
        return Err(SemanticError::AliasedLink { register: target });
    }

    let next = AnalysisPoint::new(at.location.wrapping_add(4));
    let after_slot = AnalysisPoint::new(at.location.wrapping_add(8));
    let mut accesses = Vec::new();
    let mut references = Vec::new();
    instruction_accesses(instruction, status_fr, &mut accesses, &mut references);
    let control_flow = control_flow(instruction, next, after_slot);
    if let Some(occurrence) = control_flow.trap_occurrence() {
        exception_state(&mut accesses, occurrence);
    }
    Ok(InstructionSemantics {
        control_flow,
        location_accesses: accesses,
        static_references: references,
    })
}

// VR43xx User's Manual pp. 369 and 434. Classify by the original
// instruction, including branches whose likely slot is certainly annulled.
fn is_transfer(i: &Instruction) -> bool {
    matches!(
        i,
        Instruction::Jump { .. }
            | Instruction::JumpRegister { .. }
            | Instruction::EqualityBranch { .. }
            | Instruction::SignBranch { .. }
            | Instruction::CoprocessorBranch { .. }
    )
}

pub(crate) fn validate_slot(
    transfer: &Instruction,
    slot: &Instruction,
    location: crate::CodeLocation,
) -> Result<(), SemanticError> {
    if is_transfer(transfer)
        && (is_transfer(slot)
            || matches!(slot, Instruction::Cp0(Cp0Operation::ReturnFromException)))
    {
        return Err(SemanticError::IllegalDelaySlot {
            location,
            transfer: transfer.form(),
            slot: slot.form(),
        });
    }
    Ok(())
}

fn control_flow(
    instruction: &Instruction,
    next: AnalysisPoint,
    after_slot: AnalysisPoint,
) -> ControlFlow {
    match *instruction {
        Instruction::EqualityBranch { likely, target, .. }
        | Instruction::SignBranch { likely, target, .. }
        | Instruction::CoprocessorBranch { likely, target, .. } => {
            branch_flow(instruction, target, likely, next, after_slot)
        }
        Instruction::Jump { link, target } => ControlFlow::delayed_jump(
            ControlTarget::Direct(AnalysisPoint::new(target)),
            link.then_some(after_slot),
            next,
        ),
        Instruction::JumpRegister {
            link,
            target: source,
        } => {
            let target = if source == GeneralRegister::ZERO {
                ControlTarget::Direct(AnalysisPoint::new(0))
            } else {
                ControlTarget::Indirect(IndirectTarget::Register(source))
            };
            let linked = link.is_some_and(|r| r != GeneralRegister::ZERO);
            ControlFlow::delayed_jump(target, linked.then_some(after_slot), next)
        }
        Instruction::SystemCall { code } => trap_flow(Boundary::SystemCall(code), next, false),
        Instruction::Breakpoint { code } => trap_flow(Boundary::Breakpoint(code), next, false),
        Instruction::TrapRegister { .. } | Instruction::TrapImmediate { .. } => {
            match trap_predicate(instruction) {
                Some(false) => ControlFlow {
                    action: ControlAction::Continue,
                    fallthrough: Some(next),
                    delay_slot: None,
                },
                known => trap_flow(Boundary::IntegerTrap, next, known.is_none()),
            }
        }
        Instruction::Cp0(Cp0Operation::ReturnFromException) => ControlFlow {
            action: ControlAction::ExceptionReturn {
                target: IndirectTarget::ExceptionReturn,
            },
            fallthrough: None,
            delay_slot: None,
        },
        _ => ControlFlow {
            action: ControlAction::Continue,
            fallthrough: Some(next),
            delay_slot: None,
        },
    }
}

fn branch_flow(
    instruction: &Instruction,
    target: u64,
    likely: bool,
    next: AnalysisPoint,
    after_slot: AnalysisPoint,
) -> ControlFlow {
    let taken = match *instruction {
        Instruction::EqualityBranch {
            left,
            right,
            condition,
            ..
        } if left == right => Some(condition == crate::EqualityCondition::Equal),
        Instruction::SignBranch {
            source, condition, ..
        } if source == GeneralRegister::ZERO => Some(matches!(
            condition,
            crate::SignCondition::GreaterThanOrEqualZero
                | crate::SignCondition::LessThanOrEqualZero
        )),
        _ => None,
    };
    let link = matches!(instruction, Instruction::SignBranch { link: true, .. });

    ControlFlow::delayed_branch(
        AnalysisPoint::new(target),
        link.then_some(after_slot),
        DelaySlot {
            point: next,
            execution: if likely {
                DelaySlotExecution::WhenTransferOccurs
            } else {
                DelaySlotExecution::Always
            },
        },
        after_slot,
        taken,
    )
}

fn trap_predicate(instruction: &Instruction) -> Option<bool> {
    use crate::TrapCondition::*;
    match *instruction {
        Instruction::TrapRegister {
            condition,
            left,
            right,
            ..
        } if left == right => Some(matches!(
            condition,
            Equal | GreaterThanOrEqual | GreaterThanOrEqualUnsigned
        )),
        Instruction::TrapRegister {
            condition,
            right: GeneralRegister::ZERO,
            ..
        }
        | Instruction::TrapImmediate {
            condition,
            immediate: 0,
            ..
        } if matches!(condition, GreaterThanOrEqualUnsigned | LessThanUnsigned) => {
            Some(condition == GreaterThanOrEqualUnsigned)
        }
        Instruction::TrapImmediate {
            condition,
            source: GeneralRegister::ZERO,
            immediate,
        } => {
            // The signed field is extended before any unsigned comparison.
            Some(match condition {
                Equal | GreaterThanOrEqualUnsigned => immediate == 0,
                NotEqual | LessThanUnsigned => immediate != 0,
                GreaterThanOrEqual => immediate <= 0,
                LessThan => immediate > 0,
            })
        }
        _ => None,
    }
}

fn trap_flow(kind: Boundary, next: AnalysisPoint, conditional: bool) -> ControlFlow {
    ControlFlow {
        action: ControlAction::Boundary(ControlBoundary::Trap {
            kind,
            target: Some(ControlTarget::Indirect(
                IndirectTarget::GeneralExceptionVector,
            )),
            resume: None,
        }),
        fallthrough: conditional.then_some(next),
        delay_slot: None,
    }
}

fn instruction_accesses(
    instruction: &Instruction,
    status_fr: StatusFr,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    use Instruction::*;
    match *instruction {
        ThreeRegister {
            destination,
            left,
            right,
            ..
        } => {
            read_gprs(accesses, [left, right]);
            write_gpr(accesses, destination);
        }
        ImmediateArithmetic {
            destination,
            source,
            ..
        }
        | LogicalImmediate {
            destination,
            source,
            ..
        }
        | ShiftImmediate {
            destination,
            source,
            ..
        } => {
            read_gpr(accesses, source);
            write_gpr(accesses, destination);
        }
        LoadUpperImmediate { destination, .. } => write_gpr(accesses, destination),
        ShiftVariable {
            destination,
            source,
            amount_register,
            ..
        } => {
            read_gprs(accesses, [source, amount_register]);
            write_gpr(accesses, destination);
        }
        MultiplyDivide { left, right, .. } => {
            read_gprs(accesses, [left, right]);
            for state in [ImplicitState::Hi, ImplicitState::Lo] {
                write(
                    accesses,
                    Location::Implicit(state),
                    AccessOccurrence::Always,
                );
            }
        }
        MoveFromSpecial {
            source,
            destination,
        } => {
            read(accesses, special(source), AccessOccurrence::Always);
            write_gpr(accesses, destination);
        }
        MoveToSpecial {
            source,
            destination,
        } => {
            read_gpr(accesses, source);
            write(accesses, special(destination), AccessOccurrence::Always);
        }
        Memory {
            operation,
            register,
            base,
            offset,
        } => cpu_memory(operation, register, base, offset, accesses, references),
        EqualityBranch { left, right, .. } => {
            read_gprs(accesses, [left, right]);
        }
        SignBranch { link, source, .. } => {
            read_gpr(accesses, source);
            if link {
                write_gpr(accesses, GeneralRegister::RA);
            }
        }
        Jump { link, target: _ } => {
            if link {
                write_gpr(accesses, GeneralRegister::RA);
            }
        }
        JumpRegister { link, target } => {
            read_gpr(accesses, target);
            if let Some(destination) = link {
                write_gpr(accesses, destination);
            }
        }
        SystemCall { .. } | Breakpoint { .. } => {}
        Synchronize => write(
            accesses,
            Location::Implicit(ImplicitState::MemoryOrdering),
            AccessOccurrence::Always,
        ),
        TrapRegister { left, right, .. } => {
            read_gprs(accesses, [left, right]);
        }
        TrapImmediate { source, .. } => {
            read_gpr(accesses, source);
        }
        MoveFromCp0 { .. } | MoveToCp0 { .. } => {
            with_cp0_transfer(instruction, |events| accesses.extend_from_slice(events));
        }
        MoveFromFpu {
            doubleword,
            destination,
            source,
        } => {
            read(
                accesses,
                Location::Floating(fpr(status_fr, source, if doubleword { 8 } else { 4 })),
                AccessOccurrence::Always,
            );
            write_gpr(accesses, destination);
        }
        MoveToFpu {
            doubleword,
            source,
            destination,
        } => {
            read_gpr(accesses, source);
            write(
                accesses,
                Location::Floating(fgr_write(
                    status_fr,
                    destination,
                    if doubleword { 8 } else { 4 },
                )),
                AccessOccurrence::Always,
            );
        }
        MoveControlFromFpu {
            destination,
            source,
        } => {
            read(
                accesses,
                Location::FpuControl(source),
                AccessOccurrence::Always,
            );
            write_gpr(accesses, destination);
        }
        MoveControlToFpu {
            source,
            destination,
        } => {
            read_gpr(accesses, source);
            write(
                accesses,
                Location::FpuControl(destination),
                AccessOccurrence::Always,
            );
        }
        MoveFromCoprocessor2 {
            destination,
            source,
            ..
        } => {
            read(
                accesses,
                Location::Coprocessor2(source),
                AccessOccurrence::Always,
            );
            write_gpr(accesses, destination);
        }
        MoveToCoprocessor2 {
            source,
            destination,
            ..
        } => {
            read_gpr(accesses, source);
            write(
                accesses,
                Location::Coprocessor2(destination),
                AccessOccurrence::Always,
            );
        }
        MoveControlFromCoprocessor2 {
            destination,
            source,
        } => {
            read(
                accesses,
                Location::Coprocessor2Control(source),
                AccessOccurrence::Always,
            );
            write_gpr(accesses, destination);
        }
        MoveControlToCoprocessor2 {
            source,
            destination,
        } => {
            read_gpr(accesses, source);
            write(
                accesses,
                Location::Coprocessor2Control(destination),
                AccessOccurrence::Always,
            );
        }
        CoprocessorBranch { coprocessor, .. } => {
            read(
                accesses,
                coprocessor_condition(coprocessor),
                AccessOccurrence::Always,
            );
        }
        CoprocessorMemory {
            operation,
            register,
            base,
            offset,
        } => coprocessor_memory(
            operation, register, base, offset, status_fr, accesses, references,
        ),
        Cp0(operation) => cp0_operation(operation, accesses),
        Cache {
            operation,
            base,
            offset,
        } => {
            read_gpr(accesses, base);
            write(
                accesses,
                Location::Implicit(ImplicitState::Cache(operation.value())),
                AccessOccurrence::Always,
            );
            add_address_reference(references, base, offset);
        }
        FloatingBinary {
            format,
            destination,
            left,
            right,
            ..
        } => {
            let width = floating_width(format);
            read_fprs(accesses, status_fr, [(left, width), (right, width)]);
            write_fpr(accesses, status_fr, destination);
            floating_arithmetic_state(accesses, true);
        }
        FloatingUnary {
            operation,
            format,
            destination,
            source,
        } => {
            let width = floating_width(format);
            read_fpr(accesses, status_fr, source, width);
            write_fpr(accesses, status_fr, destination);
            use crate::FloatingUnaryOperation::*;
            match operation {
                Move => {}
                AbsoluteValue | Negate => floating_arithmetic_state(accesses, false),
                SquareRoot => floating_arithmetic_state(accesses, true),
            }
        }
        FloatingRoundToInteger {
            source_format,
            destination,
            source,
            ..
        } => {
            read_fpr(accesses, status_fr, source, floating_width(source_format));
            write_fpr(accesses, status_fr, destination);
            floating_arithmetic_state(accesses, false);
        }
        FloatingConvert {
            source_format,
            destination_format,
            destination,
            source,
        } => {
            read_fpr(accesses, status_fr, source, numeric_width(source_format));
            write_fpr(accesses, status_fr, destination);
            // CVT.D.S and CVT.D.W are exact (NEC p. 573).
            let exact = destination_format == NumericFormat::Floating(FloatingFormat::Double)
                && matches!(
                    source_format,
                    NumericFormat::Floating(FloatingFormat::Single)
                        | NumericFormat::Fixed(FixedFormat::Word)
                );
            floating_arithmetic_state(accesses, !exact);
        }
        FloatingCompare {
            format,
            left,
            right,
            ..
        } => {
            let width = floating_width(format);
            read_fprs(accesses, status_fr, [(left, width), (right, width)]);
            write(
                accesses,
                Location::FpuState(FpuState::Condition),
                AccessOccurrence::Always,
            );
            floating_exceptions(accesses, AccessOccurrence::Conditional);
        }
    }
}

fn cpu_memory(
    operation: MemoryOperation,
    register: GeneralRegister,
    base: GeneralRegister,
    offset: i16,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    read_gpr(accesses, base);
    let (load, width, linked, conditional) = cpu_memory_kind(operation);
    let access = MemoryLocation {
        address: MemoryAddress { base, offset },
        width,
        selection: match operation {
            MemoryOperation::LoadWordLeft
            | MemoryOperation::StoreWordLeft
            | MemoryOperation::LoadDoublewordLeft
            | MemoryOperation::StoreDoublewordLeft => ByteSelection::From { element_bytes: 1 },
            MemoryOperation::LoadWordRight
            | MemoryOperation::StoreWordRight
            | MemoryOperation::LoadDoublewordRight
            | MemoryOperation::StoreDoublewordRight => ByteSelection::Through { element_bytes: 1 },
            _ => ByteSelection::Contiguous,
        },
    };
    let memory = Location::Memory(access);
    if load {
        read(accesses, memory, AccessOccurrence::Always);
        if let MemoryWidth::Merge(size) = width
            && register != GeneralRegister::ZERO
            && register != base
        {
            let old = Location::GeneralRegister(register);
            if base != GeneralRegister::ZERO {
                read(accesses, old, AccessOccurrence::Conditional);
            } else if access
                .bytes()
                .offsets(0)
                .is_some_and(|r| r.len() < usize::from(size))
            {
                read(accesses, old, AccessOccurrence::Always);
            }
        }
        write_gpr(accesses, register);
    } else {
        read_gpr(accesses, register);
        write(
            accesses,
            memory,
            if conditional {
                AccessOccurrence::Conditional
            } else {
                AccessOccurrence::Always
            },
        );
        if conditional {
            write_gpr(accesses, register);
        }
    }
    if linked {
        write(
            accesses,
            Location::Cp0(Cp0Register::LoadLinkedAddress),
            AccessOccurrence::Always,
        );
        write(
            accesses,
            Location::Implicit(ImplicitState::LoadLinkedReservation),
            AccessOccurrence::Always,
        );
    }
    if conditional {
        // SC/SCD test LLbit. ERET clears it (NEC ch. 3).
        read(
            accesses,
            Location::Implicit(ImplicitState::LoadLinkedReservation),
            AccessOccurrence::Always,
        );
    }
    add_memory_reference(
        references,
        access,
        if load {
            ReferenceKind::Read
        } else {
            ReferenceKind::Write
        },
        if conditional {
            AccessOccurrence::Conditional
        } else {
            AccessOccurrence::Always
        },
    );
}

fn cpu_memory_kind(operation: MemoryOperation) -> (bool, MemoryWidth, bool, bool) {
    use MemoryOperation::*;
    match operation {
        LoadByte | LoadByteUnsigned => (true, MemoryWidth::Known(1), false, false),
        LoadHalfword | LoadHalfwordUnsigned => (true, MemoryWidth::Known(2), false, false),
        LoadWord | LoadWordUnsigned => (true, MemoryWidth::Known(4), false, false),
        LoadDoubleword => (true, MemoryWidth::Known(8), false, false),
        LoadWordLeft | LoadWordRight => (true, MemoryWidth::Merge(4), false, false),
        LoadDoublewordLeft | LoadDoublewordRight => (true, MemoryWidth::Merge(8), false, false),
        LoadLinked => (true, MemoryWidth::Known(4), true, false),
        LoadLinkedDoubleword => (true, MemoryWidth::Known(8), true, false),
        StoreByte => (false, MemoryWidth::Known(1), false, false),
        StoreHalfword => (false, MemoryWidth::Known(2), false, false),
        StoreWord => (false, MemoryWidth::Known(4), false, false),
        StoreDoubleword => (false, MemoryWidth::Known(8), false, false),
        StoreWordLeft | StoreWordRight => (false, MemoryWidth::Merge(4), false, false),
        StoreDoublewordLeft | StoreDoublewordRight => (false, MemoryWidth::Merge(8), false, false),
        StoreConditional => (false, MemoryWidth::Known(4), false, true),
        StoreConditionalDoubleword => (false, MemoryWidth::Known(8), false, true),
    }
}

fn coprocessor_memory(
    operation: CoprocessorMemoryOperation,
    register: CoprocessorMemoryRegister,
    base: GeneralRegister,
    offset: i16,
    status_fr: StatusFr,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    read_gpr(accesses, base);
    let (load, width) = match operation {
        CoprocessorMemoryOperation::LoadWord => (true, 4),
        CoprocessorMemoryOperation::StoreWord => (false, 4),
        CoprocessorMemoryOperation::LoadDoubleword => (true, 8),
        CoprocessorMemoryOperation::StoreDoubleword => (false, 8),
    };
    let access = MemoryLocation {
        address: MemoryAddress { base, offset },
        width: MemoryWidth::Known(width),
        selection: ByteSelection::Contiguous,
    };
    let memory = Location::Memory(access);
    let register = match register {
        CoprocessorMemoryRegister::FloatingPoint(register) => Location::Floating(if load {
            fgr_write(status_fr, register, width)
        } else {
            fpr(status_fr, register, width)
        }),
        CoprocessorMemoryRegister::Coprocessor2(register) => Location::Coprocessor2(register),
    };
    if load {
        read(accesses, memory, AccessOccurrence::Always);
        write(accesses, register, AccessOccurrence::Always);
    } else {
        read(accesses, register, AccessOccurrence::Always);
        write(accesses, memory, AccessOccurrence::Always);
    }
    add_memory_reference(
        references,
        access,
        if load {
            ReferenceKind::Read
        } else {
            ReferenceKind::Write
        },
        AccessOccurrence::Always,
    );
}

// U10504E §§5.4 and 6.3. A transfer has at most four independent
// accesses. The GPR is omitted if it is r0. The remaining CP0 pairs
// (register, direction) are distinct and therefore need no alias scan.
fn with_cp0_transfer<R>(
    op: &Instruction,
    visit: impl FnOnce(&[LocationAccess<Location>]) -> R,
) -> R {
    use AccessKind::{Read, Write};
    use Cp0Register::*;
    let event = |location, kind| LocationAccess {
        location,
        kind,
        occurrence: AccessOccurrence::Always,
    };
    let (source, dest) = match *op {
        Instruction::MoveFromCp0 {
            source,
            destination,
            ..
        } => {
            let items = [
                event(Location::Cp0(source), Read),
                event(Location::GeneralRegister(destination), Write),
            ];
            return visit(&items[..1 + usize::from(destination != GeneralRegister::ZERO)]);
        }
        Instruction::MoveToCp0 {
            source,
            destination,
            ..
        } => (source, destination),
        _ => unreachable!("expected a CP0 register transfer"),
    };
    let gpr = event(Location::GeneralRegister(source), Read);
    let first = usize::from(source == GeneralRegister::ZERO);
    let selected = event(Location::Cp0(dest), Write);
    match dest {
        // Software writes to read-only registers have no CP0 destination.
        Random | BadVirtualAddress | ProcessorRevision | CacheError => visit(&[gpr][first..]),
        // Software changes PTEBase or IP1:0. Other fields survive.
        Context | ExtendedContext | Cause => {
            visit(&[gpr, event(Location::Cp0(dest), Read), selected][first..])
        }
        Wired => visit(&[gpr, selected, event(Location::Cp0(Random), Write)][first..]),
        // Acknowledge only the timer request in Cause.IP7.
        Compare => visit(
            &[
                gpr,
                selected,
                event(Location::Cp0(Cause), Read),
                event(Location::Cp0(Cause), Write),
            ][first..],
        ),
        _ => visit(&[gpr, selected][first..]),
    }
}

fn cp0_operation(operation: Cp0Operation, accesses: &mut Vec<LocationAccess<Location>>) {
    use Cp0Operation::*;
    match operation {
        ReadIndexedTlbEntry => {
            read(
                accesses,
                Location::Cp0(Cp0Register::Index),
                AccessOccurrence::Always,
            );
            read(
                accesses,
                Location::Implicit(ImplicitState::Tlb),
                AccessOccurrence::Always,
            );
            for register in [
                Cp0Register::EntryHi,
                Cp0Register::EntryLo0,
                Cp0Register::EntryLo1,
                Cp0Register::PageMask,
            ] {
                write(accesses, Location::Cp0(register), AccessOccurrence::Always);
            }
        }
        WriteIndexedTlbEntry | WriteRandomTlbEntry => {
            let selector = if operation == WriteIndexedTlbEntry {
                Cp0Register::Index
            } else {
                Cp0Register::Random
            };
            read(accesses, Location::Cp0(selector), AccessOccurrence::Always);
            for register in [
                Cp0Register::EntryHi,
                Cp0Register::EntryLo0,
                Cp0Register::EntryLo1,
                Cp0Register::PageMask,
            ] {
                read(accesses, Location::Cp0(register), AccessOccurrence::Always);
            }
            write(
                accesses,
                Location::Implicit(ImplicitState::Tlb),
                AccessOccurrence::Always,
            );
        }
        ProbeTlb => {
            read(
                accesses,
                Location::Cp0(Cp0Register::EntryHi),
                AccessOccurrence::Always,
            );
            read(
                accesses,
                Location::Implicit(ImplicitState::Tlb),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::Cp0(Cp0Register::Index),
                AccessOccurrence::Always,
            );
        }
        ReturnFromException => {
            read(
                accesses,
                Location::Cp0(Cp0Register::Status),
                AccessOccurrence::Always,
            );
            for register in [
                Cp0Register::ExceptionProgramCounter,
                Cp0Register::ErrorExceptionProgramCounter,
            ] {
                read(
                    accesses,
                    Location::Cp0(register),
                    AccessOccurrence::Conditional,
                );
            }
            write(
                accesses,
                Location::Implicit(ImplicitState::LoadLinkedReservation),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::Cp0(Cp0Register::Status),
                AccessOccurrence::Always,
            );
        }
    }
}

fn exception_state(accesses: &mut Vec<LocationAccess<Location>>, occurrence: AccessOccurrence) {
    for register in [Cp0Register::Status, Cp0Register::Cause] {
        // Exception entry preserves unrelated status and pending IP bits.
        read(accesses, Location::Cp0(register), occurrence);
        write(accesses, Location::Cp0(register), occurrence);
    }
    // A nested exception preserves EPC while Status.EXL is set.
    write(
        accesses,
        Location::Cp0(Cp0Register::ExceptionProgramCounter),
        AccessOccurrence::Conditional,
    );
}

fn floating_arithmetic_state(accesses: &mut Vec<LocationAccess<Location>>, reads_rounding: bool) {
    if reads_rounding {
        read(
            accesses,
            Location::FpuState(FpuState::RoundingMode),
            AccessOccurrence::Always,
        );
    }
    // FCR31 Cause is replaced even on exact arithmetic (NEC pp. 213-214).
    floating_exceptions(accesses, AccessOccurrence::Always);
}

fn floating_exceptions(accesses: &mut Vec<LocationAccess<Location>>, when: AccessOccurrence) {
    // This location includes cumulative flags and enables.
    let state = Location::FpuState(FpuState::ExceptionState);
    read(accesses, state, when);
    write(accesses, state, when);
}

fn coprocessor_condition(coprocessor: Coprocessor) -> Location {
    match coprocessor {
        Coprocessor::SystemControl => Location::Cp0(Cp0Register::Cause),
        Coprocessor::FloatingPoint => Location::FpuState(FpuState::Condition),
        Coprocessor::Coprocessor2 => Location::Coprocessor2Control(
            Coprocessor2ControlRegister::new(31).expect("31 fits CP2 control selector"),
        ),
    }
}

fn special(register: SpecialRegister) -> Location {
    Location::Implicit(match register {
        SpecialRegister::Hi => ImplicitState::Hi,
        SpecialRegister::Lo => ImplicitState::Lo,
    })
}

fn floating_width(format: FloatingFormat) -> u8 {
    match format {
        FloatingFormat::Single => 4,
        FloatingFormat::Double => 8,
    }
}

fn fixed_width(format: FixedFormat) -> u8 {
    match format {
        FixedFormat::Word => 4,
        FixedFormat::Longword => 8,
    }
}

fn numeric_width(format: NumericFormat) -> u8 {
    match format {
        NumericFormat::Floating(format) => floating_width(format),
        NumericFormat::Fixed(format) => fixed_width(format),
    }
}

fn fpr(status_fr: StatusFr, register: FloatingRegister, byte_len: u8) -> FloatingStorage {
    FloatingStorage {
        byte_offset: match status_fr {
            StatusFr::Zero => u16::from(register.index()) * 4,
            StatusFr::One => u16::from(register.index()) * 8,
        },
        byte_len,
    }
}

fn read_fpr(
    accesses: &mut Vec<LocationAccess<Location>>,
    status_fr: StatusFr,
    register: FloatingRegister,
    width: u8,
) {
    read(
        accesses,
        Location::Floating(fpr(status_fr, register, width)),
        AccessOccurrence::Always,
    );
}

// LWC1 and MTC1 replace one entire FGR, including undefined high
// bits in FR=1. A word transfer in FR=0 leaves its mate untouched.
// NEC U10504EJ7V0UM00 pp. 593, 596.
fn fgr_write(status_fr: StatusFr, register: FloatingRegister, width: u8) -> FloatingStorage {
    fpr(
        status_fr,
        register,
        match status_fr {
            StatusFr::Zero => width,
            StatusFr::One => 8,
        },
    )
}

// StoreFPR replaces the *logical* 64-bit register in both modes.
// A single/word result makes the upper half undefined, including
// the odd FGR of a pair in FR=0 (NEC pp. 557–558).
fn write_fpr(
    accesses: &mut Vec<LocationAccess<Location>>,
    status_fr: StatusFr,
    register: FloatingRegister,
) {
    write(
        accesses,
        Location::Floating(fpr(status_fr, register, 8)),
        AccessOccurrence::Always,
    );
}

fn read_fprs<const N: usize>(
    accesses: &mut Vec<LocationAccess<Location>>,
    status_fr: StatusFr,
    registers: [(FloatingRegister, u8); N],
) {
    for (register, width) in registers {
        read_fpr(accesses, status_fr, register, width);
    }
}

trait GprInputs {
    fn visit(self, visitor: impl FnMut(GeneralRegister));
}

impl GprInputs for GeneralRegister {
    fn visit(self, mut visitor: impl FnMut(GeneralRegister)) {
        visitor(self);
    }
}

impl<const N: usize> GprInputs for [GeneralRegister; N] {
    fn visit(self, mut visitor: impl FnMut(GeneralRegister)) {
        for register in self {
            visitor(register);
        }
    }
}

fn read_gprs(registers: &mut Vec<LocationAccess<Location>>, inputs: impl GprInputs) {
    inputs.visit(|register| read_gpr(registers, register));
}

fn read_gpr(accesses: &mut Vec<LocationAccess<Location>>, register: GeneralRegister) {
    if register != GeneralRegister::ZERO {
        read(
            accesses,
            Location::GeneralRegister(register),
            AccessOccurrence::Always,
        );
    }
}

fn write_gpr(accesses: &mut Vec<LocationAccess<Location>>, register: GeneralRegister) {
    if register != GeneralRegister::ZERO {
        write(
            accesses,
            Location::GeneralRegister(register),
            AccessOccurrence::Always,
        );
    }
}

fn add_address_reference(
    references: &mut Vec<StaticReference<Reference>>,
    base: GeneralRegister,
    offset: i16,
) {
    if base == GeneralRegister::ZERO {
        add_reference(
            references,
            StaticReference {
                target: Reference::Address(offset as i64 as u64),
                kind: ReferenceKind::Address,
                occurrence: AccessOccurrence::Always,
            },
        );
    }
}

fn add_memory_reference(
    references: &mut Vec<StaticReference<Reference>>,
    access: MemoryLocation,
    kind: ReferenceKind,
    occurrence: AccessOccurrence,
) {
    if access.address.base == GeneralRegister::ZERO
        && let Some(target) = access.resolve(0)
    {
        add_reference(
            references,
            StaticReference {
                target,
                kind,
                occurrence,
            },
        );
    }
}

fn width_bytes(width: MemoryWidth) -> u8 {
    match width {
        MemoryWidth::Known(bytes) | MemoryWidth::Merge(bytes) => bytes,
    }
}

fn read(
    accesses: &mut Vec<LocationAccess<Location>>,
    location: Location,
    occurrence: AccessOccurrence,
) {
    access(accesses, location, AccessKind::Read, occurrence);
}

fn write(
    accesses: &mut Vec<LocationAccess<Location>>,
    location: Location,
    occurrence: AccessOccurrence,
) {
    access(accesses, location, AccessKind::Write, occurrence);
}

fn access(
    accesses: &mut Vec<LocationAccess<Location>>,
    location: Location,
    kind: AccessKind,
    occurrence: AccessOccurrence,
) {
    let candidate = LocationAccess {
        location,
        kind,
        occurrence,
    };
    if !accesses.contains(&candidate) {
        accesses.push(candidate);
    }
}

fn add_reference(
    references: &mut Vec<StaticReference<Reference>>,
    candidate: StaticReference<Reference>,
) {
    if !references.contains(&candidate) {
        references.push(candidate);
    }
}

pub(crate) fn storage_relation(left: &Location, right: &Location) -> StorageRelation {
    if left == right {
        return StorageRelation::Same;
    }
    match (left, right) {
        (Location::Floating(left), Location::Floating(right)) => range_relation(
            u64::from(left.byte_offset),
            left.byte_len,
            u64::from(right.byte_offset),
            right.byte_len,
        ),
        (Location::FpuControl(FpuControlRegister::ControlStatus), Location::FpuState(_))
        | (Location::FpuState(_), Location::FpuControl(FpuControlRegister::ControlStatus)) => {
            StorageRelation::Overlapping
        }
        (Location::Memory(left), Location::Memory(right)) => left.relation(*right),
        _ => StorageRelation::Disjoint,
    }
}

fn range_relation(left: u64, left_len: u8, right: u64, right_len: u8) -> StorageRelation {
    let overlap = (0..u64::from(left_len)).any(|left_offset| {
        (0..u64::from(right_len)).any(|right_offset| left + left_offset == right + right_offset)
    });
    if overlap {
        StorageRelation::Overlapping
    } else {
        StorageRelation::Disjoint
    }
}
