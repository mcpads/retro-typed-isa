//! Complete static meaning for the Sony/Toshiba R5900 profile.

mod slices;
use slices::{LOW_HALFWORDS, LOW_WORDS, Slices};

use typed_isa_core::{
    AccessKind, AccessOccurrence, ByteSelection, ControlAction, ControlBoundary, ControlTarget,
    DelaySlot, DelaySlotExecution, LocationAccess, ReferenceKind, RelativeBytes, StaticReference,
    StorageRelation,
};

use crate::{
    EncodeError, FloatingControlRegister, FloatingRegister, GeneralRegister, Instruction,
    InstructionForm, Operands, PerformanceCounter, SystemControlRegister, VectorControlRegister,
    VectorDestinationMask, VectorFloatingRegister, VectorIntegerRegister, VectorLane,
};

/// Placed R5900 instruction used by static analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnalysisPoint {
    /// 32-bit virtual instruction address.
    pub location: crate::CodeLocation,
}

impl AnalysisPoint {
    /// Constructs a placed R5900 instruction.
    pub const fn new(location: crate::CodeLocation) -> Self {
        Self { location }
    }
}

/// Runtime-derived R5900 control destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndirectTarget {
    /// Address held in one general-purpose register.
    Register(GeneralRegister),
    /// Address recovered from COP0 exception state by `eret`.
    ExceptionReturn,
    /// Processor-defined general exception vector.
    GeneralExceptionVector,
}

/// Synchronous R5900 trap kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// `syscall` with its embedded code.
    SystemCall(u32),
    /// `break` with its embedded code.
    Breakpoint(u32),
    /// Instruction-defined conditional integer trap.
    IntegerTrap,
    /// Signed integer arithmetic overflow.
    IntegerOverflow,
}

/// A byte range within one physical 128-bit EE general-purpose register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GeneralStorage {
    /// Physical general-purpose register.
    pub register: GeneralRegister,
    /// First referenced byte within the register.
    pub byte_offset: u8,
    /// Referenced byte count.
    pub byte_len: u8,
}

/// One of the two physical 128-bit multiply/divide registers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProductRegister {
    /// HI register, containing independently addressable HI0 and HI1 halves.
    Hi,
    /// LO register, containing independently addressable LO0 and LO1 halves.
    Lo,
}

/// A byte range within one physical HI or LO register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProductStorage {
    /// Physical product register.
    pub register: ProductRegister,
    /// First referenced byte within the register.
    pub byte_offset: u8,
    /// Referenced byte count.
    pub byte_len: u8,
}

/// EE breakpoint register outside the ordinary COP0 selector set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DebugRegister {
    /// Breakpoint control register.
    BreakpointControl,
    /// Data address breakpoint register.
    DataAddress,
    /// Data address breakpoint mask register.
    DataAddressMask,
    /// Data value breakpoint register.
    DataValue,
    /// Data value breakpoint mask register.
    DataValueMask,
    /// Instruction address breakpoint register.
    InstructionAddress,
    /// Instruction address breakpoint mask register.
    InstructionAddressMask,
}

/// One FPU control/status subfield.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FpuState {
    /// Cause and sticky arithmetic flags in FCR31.
    ArithmeticFlags,
    /// Condition bit consumed by BC1 and written by comparisons.
    Condition,
}

/// VU0 state with a stable role that is not a numbered register operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VectorState {
    /// Selected lanes of the floating-point accumulator.
    Accumulator(VectorDestinationMask),
    /// Selected per-lane MAC flags.
    MacFlags(VectorDestinationMask),
    /// Aggregated current and sticky status flags.
    StatusFlags,
    /// Clipping-history flags.
    ClippingFlags,
    /// VU0 microprogram execution initiated by a macro instruction.
    MicroExecution,
}

/// Stable processor state not represented by an explicit operand register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImplicitState {
    /// Translation lookaside buffer contents.
    Tlb,
    /// Cache state selected by one cache or prefetch form.
    Cache(InstructionForm),
    /// Ordering effect established by `sync`.
    MemoryOrdering,
    /// COP0 branch condition signal.
    Coprocessor0Condition,
    /// COP2 branch condition signal.
    Coprocessor2Condition,
}

/// Symbolic effective address of one EE main-memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemoryAddress {
    /// Base general-purpose register.
    pub base: GeneralRegister,
    /// Signed byte displacement.
    pub offset: i16,
}

/// Width and merge rule of one main-memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryWidth {
    /// Fixed contiguous byte count.
    Known(u8),
    /// Left/right merge into an existing register view.
    Merge(u8),
}

/// Symbolic EE main-memory storage.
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
    pub fn resolve(self, base_value: u32) -> Option<Reference> {
        let base = if self.address.base == GeneralRegister::ZERO {
            0
        } else {
            base_value
        };
        let range = self.bytes().offsets(base as u8)?;
        Some(Reference::Memory {
            address: base.wrapping_add_signed(range.start),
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

/// Symbolic VU0 local-memory address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VectorMemoryAddress {
    /// VU integer register containing the quadword index.
    pub base: VectorIntegerRegister,
    /// Quadword displacement applied before the memory access.
    pub quadword_offset: i8,
}

/// Symbolic VU0 local-memory storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VectorMemoryLocation {
    /// Effective-address rule in VU quadword units.
    pub address: VectorMemoryAddress,
    /// Referenced 32-bit lanes within the selected quadword.
    pub lanes: VectorDestinationMask,
}

/// R5900 architectural storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// One physical byte range in a 128-bit GPR.
    General(GeneralStorage),
    /// One physical byte range in HI or LO.
    Product(ProductStorage),
    /// Shift-amount state used by funnel shifts.
    ShiftAmount,
    /// One implemented COP0 register.
    SystemControl(SystemControlRegister),
    /// One EE breakpoint register.
    Debug(DebugRegister),
    /// Performance counter control state.
    PerformanceControl,
    /// One EE performance counter.
    PerformanceCounter(PerformanceCounter),
    /// One 32-bit FPU register.
    Floating(FloatingRegister),
    /// The 32-bit FPU multiply-accumulate register.
    FloatingAccumulator,
    /// One implemented FPU control register.
    FloatingControl(FloatingControlRegister),
    /// One FPU control/status subfield.
    FpuState(FpuState),
    /// One VU0 floating register with an exact lane mask.
    VectorFloating {
        /// Physical vector register.
        register: VectorFloatingRegister,
        /// Referenced x, y, z, and w lanes.
        lanes: VectorDestinationMask,
    },
    /// One VU0 integer register.
    VectorInteger(VectorIntegerRegister),
    /// One CFC2/CTC2-visible VU0 control selector.
    VectorControl(VectorControlRegister),
    /// VU0 accumulator, flag, or micro-execution state.
    VectorState(VectorState),
    /// Stable implicit EE state.
    Implicit(ImplicitState),
    /// Symbolic EE main-memory storage.
    Memory(MemoryLocation),
    /// Symbolic VU0 local-memory storage.
    VectorMemory(VectorMemoryLocation),
}

/// Statically resolved R5900 address reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Main-memory range whose base is the constant-zero GPR.
    Memory {
        /// First referenced virtual byte address.
        address: u32,
        /// Number of bytes actually transferred.
        byte_len: u8,
    },
    /// Statically formed main-memory address without a claimed transfer.
    Address(u32),
    /// Direct VU0 local-memory byte range based on constant VI0.
    VectorMemory {
        /// First byte in VU0 data memory.
        address: u32,
        /// Referenced byte count.
        byte_len: u8,
    },
    /// Direct VU0 MicroMem subroutine entry.
    VectorMicrocode(u32),
}

/// Failure to form sound R5900 static facts.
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
    /// A link would overwrite the register supplying the jump or branch input.
    #[error("link and source registers coincide at {register:?}")]
    AliasedLink {
        /// Register selected for both operands.
        register: GeneralRegister,
    },
    /// A packed halfword right shift uses an undefined count.
    #[error("{form:?} shift count {amount} exceeds 15")]
    UndefinedHalfwordShift {
        /// PSRAH or PSRLH.
        form: InstructionForm,
        /// The encoded five-bit count.
        amount: u8,
    },
    /// The typed instruction is not encodable by the exact profile.
    #[error(transparent)]
    Encode(#[from] EncodeError),
}

/// Shared control-flow result specialized with R5900 vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<AnalysisPoint, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with R5900 vocabulary.
pub type InstructionSemantics = typed_isa_core::InstructionSemantics<
    AnalysisPoint,
    IndirectTarget,
    Boundary,
    Location,
    Reference,
>;

pub(crate) fn semantics(
    instruction: &Instruction,
    at: AnalysisPoint,
) -> Result<InstructionSemantics, SemanticError> {
    crate::encode_word(instruction, at.location)?;
    match instruction.operands() {
        // EE Core v6.0 pp. 264, 267: sa is five encoded bits, but the
        // right shifts explicitly leave the result undefined above 15.
        // PSLLH (p. 261) uses sa[3:0] with no corresponding restriction.
        Operands::ShiftImmediate { amount, .. }
            if matches!(
                instruction.form(),
                InstructionForm::Psrah | InstructionForm::Psrlh
            ) && amount.value() > 15 =>
        {
            return Err(SemanticError::UndefinedHalfwordShift {
                form: instruction.form(),
                amount: amount.value(),
            });
        }
        Operands::JumpRegister {
            source,
            link: Some(rd),
        } if source == rd => {
            return Err(SemanticError::AliasedLink { register: *source });
        }
        Operands::BranchOne {
            source: GeneralRegister::RA,
            ..
        } if is_link_branch(instruction.form()) => {
            return Err(SemanticError::AliasedLink {
                register: GeneralRegister::RA,
            });
        }
        _ => {}
    }

    let next = AnalysisPoint::new(at.location.wrapping_add(4));
    let after_slot = AnalysisPoint::new(at.location.wrapping_add(8));
    let mut accesses = Vec::new();
    let mut references = Vec::new();
    instruction_accesses(instruction, &mut accesses, &mut references);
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

// EE Core User's Manual v6.0 p. 25. The Branch-Likely category is a
// property of the instruction even if its predicate can be simplified.
fn is_transfer(i: &Instruction) -> bool {
    matches!(
        i.operands(),
        Operands::BranchTwo { .. }
            | Operands::BranchOne { .. }
            | Operands::Branch { .. }
            | Operands::Jump { .. }
            | Operands::JumpRegister { .. }
    )
}

pub(crate) fn validate_slot(
    transfer: &Instruction,
    slot: &Instruction,
    location: crate::CodeLocation,
) -> Result<(), SemanticError> {
    use InstructionForm::*;
    if is_transfer(transfer)
        && (is_transfer(slot)
            || slot.form() == Eret
            || matches!(
                slot.operands(),
                Operands::Sync { .. } | Operands::Cache { .. }
            )
            || (is_likely_branch(transfer.form())
                && matches!(slot.form(), Mtsa | Mtsab | Mtsah | Tlbr | Tlbwi | Tlbwr)))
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
    let form = instruction.form();
    match instruction.operands() {
        Operands::BranchTwo { target, .. }
        | Operands::BranchOne { target, .. }
        | Operands::Branch { target } => {
            use InstructionForm::*;
            let taken = match instruction.operands() {
                Operands::BranchTwo { left, right, .. } if left == right => {
                    Some(matches!(form, Beq | Beql))
                }
                Operands::BranchOne { source, .. } if *source == GeneralRegister::ZERO => Some(
                    matches!(form, Blez | Blezl | Bgez | Bgezl | Bgezal | Bgezall),
                ),
                _ => None,
            };
            ControlFlow::delayed_branch(
                AnalysisPoint::new(*target),
                is_link_branch(form).then_some(after_slot),
                delay_slot(next, is_likely_branch(form)),
                after_slot,
                taken,
            )
        }
        Operands::Jump { target } => ControlFlow::delayed_jump(
            ControlTarget::Direct(AnalysisPoint::new(*target)),
            (form == InstructionForm::Jal).then_some(after_slot),
            next,
        ),
        Operands::JumpRegister { source, link } => {
            let target = if *source == GeneralRegister::ZERO {
                ControlTarget::Direct(AnalysisPoint::new(0))
            } else {
                ControlTarget::Indirect(IndirectTarget::Register(*source))
            };
            let linked = link.is_some_and(|r| r != GeneralRegister::ZERO);
            ControlFlow::delayed_jump(target, linked.then_some(after_slot), next)
        }
        Operands::System { code } if form == InstructionForm::Syscall => {
            trap_flow(Boundary::SystemCall(code.value()), None)
        }
        Operands::System { code } if form == InstructionForm::Break => {
            trap_flow(Boundary::Breakpoint(code.value()), None)
        }
        Operands::TrapGeneral { .. } | Operands::TrapImmediate { .. } => {
            match trap_predicate(instruction) {
                Some(false) => ControlFlow {
                    action: ControlAction::Continue,
                    fallthrough: Some(next),
                    delay_slot: None,
                },
                known => trap_flow(Boundary::IntegerTrap, known.is_none().then_some(next)),
            }
        }
        _ if may_overflow(instruction) => trap_flow(Boundary::IntegerOverflow, Some(next)),
        _ if form == InstructionForm::Eret => ControlFlow {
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

fn delay_slot(point: AnalysisPoint, likely: bool) -> DelaySlot<AnalysisPoint> {
    DelaySlot {
        point,
        execution: if likely {
            DelaySlotExecution::WhenTransferOccurs
        } else {
            DelaySlotExecution::Always
        },
    }
}

fn trap_flow(kind: Boundary, fallthrough: Option<AnalysisPoint>) -> ControlFlow {
    ControlFlow {
        action: ControlAction::Boundary(ControlBoundary::Trap {
            kind,
            target: Some(ControlTarget::Indirect(
                IndirectTarget::GeneralExceptionVector,
            )),
            resume: None,
        }),
        fallthrough,
        delay_slot: None,
    }
}

fn instruction_accesses(
    instruction: &Instruction,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let form = instruction.form();
    let destination_occurrence = if may_overflow(instruction) {
        AccessOccurrence::Conditional
    } else {
        AccessOccurrence::Always
    };
    match instruction.operands() {
        Operands::None => none_accesses(form, accesses),
        Operands::ThreeGeneral {
            destination,
            left,
            right,
        } if matches!(form, InstructionForm::Movn | InstructionForm::Movz) => {
            read_gpr(accesses, *right, 8);
            if *right != GeneralRegister::ZERO || form == InstructionForm::Movz {
                let occurrence = if *right == GeneralRegister::ZERO {
                    AccessOccurrence::Always
                } else {
                    AccessOccurrence::Conditional
                };
                if left != right && *left != GeneralRegister::ZERO {
                    read(
                        accesses,
                        Location::General(GeneralStorage {
                            register: *left,
                            byte_offset: 0,
                            byte_len: 8,
                        }),
                        occurrence,
                    );
                }
                write_gpr(accesses, *destination, 8, occurrence);
            }
        }
        Operands::ThreeGeneral {
            destination,
            left,
            right,
        } => {
            let width = if is_scalar_three_general(form) { 8 } else { 16 };
            let (rs, rt) = slices::pair(form, width);
            rs.read_gpr(accesses, *left);
            rt.read_gpr(accesses, *right);
            write_gpr(accesses, *destination, width, destination_occurrence);
            packed_product_accesses(form, accesses);
            if form == InstructionForm::Qfsrv {
                read(accesses, Location::ShiftAmount, AccessOccurrence::Always);
            }
        }
        Operands::TwoGeneral {
            destination,
            source,
        } => {
            // PLZCW counts two 32-bit words in the low doubleword.
            let width = if form == InstructionForm::Plzcw {
                8
            } else {
                16
            };
            let input = match form {
                InstructionForm::Pcpyh => Slices::repeated(0, 2, 8),
                InstructionForm::Pext5 => LOW_HALFWORDS,
                _ => Slices::single(0, width),
            };
            input.read_gpr(accesses, *source);
            write_gpr(accesses, *destination, width, AccessOccurrence::Always);
        }
        Operands::GeneralPair { left, right } => {
            let packed = matches!(
                form,
                InstructionForm::Pdivbw | InstructionForm::Pdivuw | InstructionForm::Pdivw
            );
            let width = if packed { 16 } else { 8 };
            read_gpr(accesses, *left, width);
            // PDIVBW broadcasts rt[15:0] across four dividends (p. 192).
            read_gpr(
                accesses,
                *right,
                if form == InstructionForm::Pdivbw {
                    2
                } else {
                    width
                },
            );
            if packed {
                write_product_full(accesses, AccessOccurrence::Always);
            } else {
                let upper = matches!(form, InstructionForm::Div1 | InstructionForm::Divu1);
                write_product_bank(accesses, upper, AccessOccurrence::Always);
            }
        }
        Operands::GeneralDestination { destination } => {
            let full = matches!(
                form,
                InstructionForm::Pmfhi
                    | InstructionForm::PmfhlLh
                    | InstructionForm::PmfhlLw
                    | InstructionForm::PmfhlSh
                    | InstructionForm::PmfhlSlw
                    | InstructionForm::PmfhlUw
                    | InstructionForm::Pmflo
            );
            general_destination_source(form, accesses);
            write_gpr(
                accesses,
                *destination,
                if full { 16 } else { 8 },
                AccessOccurrence::Always,
            );
        }
        Operands::GeneralSource { source } => {
            let bytes = match form {
                InstructionForm::Pmthi | InstructionForm::PmthlLw | InstructionForm::Pmtlo => 16,
                _ if debug_register(form).is_some() => 4,
                _ => 8,
            };
            read_gpr(accesses, *source, bytes);
            general_source_destination(form, accesses);
        }
        Operands::SignedImmediate {
            destination,
            source,
            ..
        }
        | Operands::UnsignedImmediate {
            destination,
            source,
            ..
        } => {
            read_gpr(accesses, *source, 8);
            write_gpr(accesses, *destination, 8, destination_occurrence);
        }
        Operands::LoadUpper { destination, .. } => {
            write_gpr(accesses, *destination, 8, AccessOccurrence::Always)
        }
        Operands::ShiftImmediate {
            destination,
            source,
            amount,
        } => {
            let (input, width) = slices::immediate_shift(form, amount.value());
            input.read_gpr(accesses, *source);
            write_gpr(accesses, *destination, width, AccessOccurrence::Always);
        }
        Operands::ShiftVariable {
            destination,
            source,
            amount,
        } => {
            let packed = matches!(
                form,
                InstructionForm::Psllvw | InstructionForm::Psravw | InstructionForm::Psrlvw
            );
            if packed {
                LOW_WORDS.read_gpr(accesses, *source);
                Slices::repeated(0, 1, 8).read_gpr(accesses, *amount);
            } else {
                read_gpr(
                    accesses,
                    *source,
                    if form == InstructionForm::Sllv { 4 } else { 8 },
                );
                read_gpr(accesses, *amount, 1);
            }
            write_gpr(
                accesses,
                *destination,
                if packed { 16 } else { 8 },
                AccessOccurrence::Always,
            );
        }
        Operands::Multiply {
            destination,
            left,
            right,
        } => {
            read_gpr(accesses, *left, 8);
            read_gpr(accesses, *right, 8);
            let upper = matches!(
                form,
                InstructionForm::Madd1
                    | InstructionForm::Maddu1
                    | InstructionForm::Mult1
                    | InstructionForm::Multu1
            );
            if matches!(
                form,
                InstructionForm::Madd
                    | InstructionForm::Madd1
                    | InstructionForm::Maddu
                    | InstructionForm::Maddu1
            ) {
                // MADD[U][1] concatenates one low word from HI and LO.
                Slices::single(if upper { 8 } else { 0 }, 4).products(accesses, AccessKind::Read);
            }
            write_product_bank(accesses, upper, AccessOccurrence::Always);
            if let Some(destination) = destination {
                write_gpr(accesses, *destination, 8, AccessOccurrence::Always);
            }
        }
        Operands::Jump { target: _ } => {
            if form == InstructionForm::Jal {
                write_gpr(accesses, GeneralRegister::RA, 8, AccessOccurrence::Always);
            }
        }
        Operands::JumpRegister { source, link } => {
            read_gpr(accesses, *source, 8);
            if let Some(link) = link {
                write_gpr(accesses, *link, 8, AccessOccurrence::Always);
            }
        }
        Operands::BranchTwo {
            left,
            right,
            target: _,
        } => {
            read_gpr(accesses, *left, 8);
            read_gpr(accesses, *right, 8);
            branch_accesses(form, accesses);
        }
        Operands::BranchOne { source, target: _ } => {
            read_gpr(accesses, *source, 8);
            branch_accesses(form, accesses);
        }
        Operands::Branch { .. } => branch_accesses(form, accesses),
        Operands::MemoryGeneral {
            register,
            base,
            offset,
        } => main_memory_accesses(form, *register, *base, *offset, accesses, references),
        Operands::Prefetch { base, offset, .. } => {
            read_gpr(accesses, *base, 8);
            write(
                accesses,
                Location::Implicit(ImplicitState::Cache(form)),
                AccessOccurrence::Always,
            );
            add_address_reference(references, *base, *offset);
        }
        Operands::Sync { .. } => write(
            accesses,
            Location::Implicit(ImplicitState::MemoryOrdering),
            AccessOccurrence::Always,
        ),
        Operands::System { .. } => {}
        Operands::TrapGeneral { left, right, .. } => {
            read_gpr(accesses, *left, 8);
            read_gpr(accesses, *right, 8);
        }
        Operands::TrapImmediate { source, .. } => {
            read_gpr(accesses, *source, 8);
        }
        Operands::SourceImmediate { source, .. } => {
            // MTSAB and MTSAH inspect four and three low bits, respectively.
            read_gpr(accesses, *source, 1);
            write(accesses, Location::ShiftAmount, AccessOccurrence::Always);
        }
        Operands::Cache { base, offset } => {
            read_gpr(accesses, *base, 8);
            write(
                accesses,
                Location::Implicit(ImplicitState::Cache(form)),
                AccessOccurrence::Always,
            );
            add_address_reference(references, *base, *offset);
        }
        // EE Core manual chs. 4–5 and VU manual CTC2. A word
        // comes from the low 32 bits and returns sign-extended to 64.
        Operands::SystemControl { general, control } => {
            if form == InstructionForm::Mfc0 {
                read(
                    accesses,
                    system_control_location(*control),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, 8, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general, 4);
                write_system_control(accesses, *control);
            }
        }
        Operands::Performance { general, counter } => {
            let location = if matches!(form, InstructionForm::Mfps | InstructionForm::Mtps) {
                Location::PerformanceControl
            } else {
                Location::PerformanceCounter(*counter)
            };
            if matches!(form, InstructionForm::Mfps | InstructionForm::Mfpc) {
                read(accesses, location, AccessOccurrence::Always);
                write_gpr(accesses, *general, 8, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general, 4);
                write(accesses, location, AccessOccurrence::Always);
            }
        }
        Operands::FloatingTransfer { general, floating } => {
            if form == InstructionForm::Mfc1 {
                read(
                    accesses,
                    Location::Floating(*floating),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, 8, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general, 4);
                write(
                    accesses,
                    Location::Floating(*floating),
                    AccessOccurrence::Always,
                );
            }
        }
        Operands::FloatingControl { general, control } => {
            if form == InstructionForm::Cfc1 {
                read(
                    accesses,
                    Location::FloatingControl(*control),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, 8, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general, 4);
                write(
                    accesses,
                    Location::FloatingControl(*control),
                    AccessOccurrence::Always,
                );
            }
        }
        Operands::FloatingThree {
            destination,
            left,
            right,
        } => {
            read_floating(accesses, *left);
            read_floating(accesses, *right);
            if matches!(form, InstructionForm::MaddS | InstructionForm::MsubS) {
                read(
                    accesses,
                    Location::FloatingAccumulator,
                    AccessOccurrence::Always,
                );
            }
            write_floating(accesses, *destination);
            floating_flags(accesses);
        }
        Operands::FloatingTwo {
            destination,
            source,
        } => {
            read_floating(accesses, *source);
            write_floating(accesses, *destination);
            if matches!(
                form,
                InstructionForm::AbsS | InstructionForm::NegS | InstructionForm::SqrtS
            ) {
                floating_flags(accesses);
            }
        }
        Operands::FloatingAccumulatorPair { left, right } => {
            read_floating(accesses, *left);
            read_floating(accesses, *right);
            if matches!(form, InstructionForm::MaddaS | InstructionForm::MsubaS) {
                read(
                    accesses,
                    Location::FloatingAccumulator,
                    AccessOccurrence::Always,
                );
            }
            write(
                accesses,
                Location::FloatingAccumulator,
                AccessOccurrence::Always,
            );
            floating_flags(accesses);
        }
        Operands::FloatingCompare { left, right } => {
            read_floating(accesses, *left);
            read_floating(accesses, *right);
            write(
                accesses,
                Location::FpuState(FpuState::Condition),
                AccessOccurrence::Always,
            );
        }
        Operands::FloatingMemory {
            floating,
            base,
            offset,
        } => floating_memory_accesses(form, *floating, *base, *offset, accesses, references),
        Operands::VectorControlTransfer {
            general, control, ..
        } => {
            if form == InstructionForm::Cfc2 {
                read_vector_control(accesses, *control);
                write_gpr(accesses, *general, 8, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general, 4);
                write_vector_control(accesses, *control);
            }
        }
        Operands::VectorFloatingTransfer {
            general, vector, ..
        } => {
            if form == InstructionForm::Qmfc2 {
                read_vector(accesses, *vector, VectorDestinationMask::XYZW);
                write_gpr(accesses, *general, 16, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general, 16);
                write_vector(accesses, *vector, VectorDestinationMask::XYZW);
            }
        }
        Operands::VectorMemory {
            vector,
            base,
            offset,
        } => vector_main_memory_accesses(form, *vector, *base, *offset, accesses, references),
        Operands::VectorThree {
            destination_mask,
            destination,
            left,
            right,
        } => vector_three_accesses(
            form,
            *destination_mask,
            *destination,
            *left,
            *right,
            accesses,
        ),
        Operands::VectorBroadcast {
            destination_mask,
            destination,
            left,
            right,
            broadcast,
        } => {
            read_vector(accesses, *left, *destination_mask);
            if *destination_mask != VectorDestinationMask::NONE {
                read_vector(accesses, *right, lane_mask(*broadcast));
            }
            vector_accumulator_input(form, *destination_mask, accesses);
            write_vector(accesses, *destination, *destination_mask);
            vector_flags(form, accesses);
        }
        Operands::VectorTwo {
            destination_mask,
            destination,
            source,
        } => {
            // VMR32 uses the next source field for each selected
            // destination (MR32 on p. 183, VMR32 on p. 286).
            let input = if form == InstructionForm::Vmr32 {
                let mask = destination_mask.bits();
                VectorDestinationMask::from_field((mask >> 1) | ((mask & 1) << 3))
            } else {
                *destination_mask
            };
            read_vector(accesses, *source, input);
            if *destination_mask != VectorDestinationMask::NONE {
                vector_scalar_input(form, accesses);
            }
            vector_accumulator_input(form, *destination_mask, accesses);
            write_vector(accesses, *destination, *destination_mask);
            vector_flags(form, accesses);
        }
        Operands::VectorAccumulatorPair {
            destination_mask,
            left,
            right,
        } => {
            read_vector(accesses, *left, *destination_mask);
            read_vector(accesses, *right, *destination_mask);
            vector_accumulator_update(form, *destination_mask, accesses);
            vector_flags(form, accesses);
        }
        Operands::VectorAccumulatorSource {
            destination_mask,
            source,
        } => {
            read_vector(accesses, *source, *destination_mask);
            if *destination_mask != VectorDestinationMask::NONE {
                vector_scalar_input(form, accesses);
            }
            vector_accumulator_update(form, *destination_mask, accesses);
            vector_flags(form, accesses);
        }
        Operands::VectorAccumulatorBroadcast {
            destination_mask,
            left,
            right,
            broadcast,
        } => {
            read_vector(accesses, *left, *destination_mask);
            if *destination_mask != VectorDestinationMask::NONE {
                read_vector(accesses, *right, lane_mask(*broadcast));
            }
            vector_accumulator_update(form, *destination_mask, accesses);
            vector_flags(form, accesses);
        }
        Operands::VectorIntegerThree {
            destination,
            left,
            right,
        } => {
            read_vector_integer(accesses, *left);
            read_vector_integer(accesses, *right);
            write_vector_integer(accesses, *destination);
        }
        Operands::VectorIntegerImmediate {
            destination,
            source,
            ..
        } => {
            read_vector_integer(accesses, *source);
            write_vector_integer(accesses, *destination);
        }
        Operands::VectorIntegerLoad {
            lane,
            destination,
            base,
        } => vector_integer_memory(
            false,
            VectorDestinationMask::new(lane.destination_bits()).unwrap(),
            *destination,
            *base,
            accesses,
            references,
        ),
        Operands::VectorIntegerStore {
            destination_mask,
            source,
            base,
        } => vector_integer_memory(
            true,
            *destination_mask,
            *source,
            *base,
            accesses,
            references,
        ),
        Operands::VectorMemoryUpdate {
            destination_mask,
            vector,
            base,
        } => vector_local_memory_update(
            form,
            *destination_mask,
            *vector,
            *base,
            accesses,
            references,
        ),
        Operands::VectorFieldPair {
            left,
            left_lane,
            right,
            right_lane,
        } => {
            read_vector(accesses, *left, lane_mask(*left_lane));
            read_vector(accesses, *right, lane_mask(*right_lane));
            write_vector_control(accesses, VectorControlRegister::QUOTIENT);
            update_vector_status(accesses);
        }
        Operands::VectorFieldSource { source, lane } => {
            read_vector(accesses, *source, lane_mask(*lane));
            if form == InstructionForm::Vsqrt {
                write_vector_control(accesses, VectorControlRegister::QUOTIENT);
                update_vector_status(accesses);
            } else {
                random_source_accesses(form, accesses);
            }
        }
        Operands::VectorIntegerToFloating {
            destination_mask,
            destination,
            source,
        } => {
            if *destination_mask != VectorDestinationMask::NONE {
                read_vector_integer(accesses, *source);
                write_vector(accesses, *destination, *destination_mask);
            }
        }
        Operands::VectorFloatingToInteger {
            destination,
            source,
            lane,
        } => {
            read_vector(accesses, *source, lane_mask(*lane));
            write_vector_integer(accesses, *destination);
        }
        Operands::VectorRandomDestination {
            destination_mask,
            destination,
        } => {
            // RNEXT advances R independently of dest. RGET only copies.
            if form == InstructionForm::Vrnext || *destination_mask != VectorDestinationMask::NONE {
                read_vector_control(accesses, VectorControlRegister::RANDOM);
            }
            if form == InstructionForm::Vrnext {
                write_vector_control(accesses, VectorControlRegister::RANDOM);
            }
            write_vector(accesses, *destination, *destination_mask);
        }
        Operands::VectorPairXyz { left, right } => {
            let xyz = VectorDestinationMask::XYZ;
            read_vector(accesses, *left, xyz);
            if form == InstructionForm::Vclip {
                read_vector(accesses, *right, lane_mask(VectorLane::W));
                // CLIP shifts the previous three judgments into history.
                let flags = Location::VectorState(VectorState::ClippingFlags);
                read(accesses, flags, AccessOccurrence::Always);
                write(accesses, flags, AccessOccurrence::Always);
            } else {
                read_vector(accesses, *right, xyz);
                write(
                    accesses,
                    Location::VectorState(VectorState::Accumulator(xyz)),
                    AccessOccurrence::Always,
                );
                vector_flags(form, accesses);
            }
        }
        Operands::VectorThreeXyz {
            destination,
            left,
            right,
        } => {
            let xyz = VectorDestinationMask::XYZ;
            read_vector(accesses, *left, xyz);
            read_vector(accesses, *right, xyz);
            read(
                accesses,
                Location::VectorState(VectorState::Accumulator(xyz)),
                AccessOccurrence::Always,
            );
            write_vector(accesses, *destination, xyz);
            vector_flags(form, accesses);
        }
        Operands::VectorMicroCall { target } => {
            write(
                accesses,
                Location::VectorState(VectorState::MicroExecution),
                AccessOccurrence::Always,
            );
            add_reference(
                references,
                StaticReference {
                    target: Reference::VectorMicrocode(target.byte_address()),
                    kind: ReferenceKind::Address,
                    occurrence: AccessOccurrence::Always,
                },
            );
        }
    }
}

fn none_accesses(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    match form {
        InstructionForm::Di | InstructionForm::Ei => {
            // EE Core ISA pp. 314-315. EDI, EXL, ERL and KSU gate EIE.
            read(
                accesses,
                Location::SystemControl(SystemControlRegister::Status),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::SystemControl(SystemControlRegister::Status),
                AccessOccurrence::Conditional,
            );
        }
        InstructionForm::Eret => {
            read(
                accesses,
                Location::SystemControl(SystemControlRegister::Status),
                AccessOccurrence::Always,
            );
            read(
                accesses,
                Location::SystemControl(SystemControlRegister::ExceptionProgramCounter),
                AccessOccurrence::Conditional,
            );
            read(
                accesses,
                Location::SystemControl(SystemControlRegister::ErrorExceptionProgramCounter),
                AccessOccurrence::Conditional,
            );
            write(
                accesses,
                Location::SystemControl(SystemControlRegister::Status),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Tlbp => {
            read(
                accesses,
                Location::SystemControl(SystemControlRegister::EntryHigh),
                AccessOccurrence::Always,
            );
            read(
                accesses,
                Location::Implicit(ImplicitState::Tlb),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::SystemControl(SystemControlRegister::Index),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Tlbr => {
            read(
                accesses,
                Location::SystemControl(SystemControlRegister::Index),
                AccessOccurrence::Always,
            );
            read(
                accesses,
                Location::Implicit(ImplicitState::Tlb),
                AccessOccurrence::Always,
            );
            for register in tlb_entry_registers() {
                write(
                    accesses,
                    Location::SystemControl(register),
                    AccessOccurrence::Always,
                );
            }
        }
        InstructionForm::Tlbwi | InstructionForm::Tlbwr => {
            read(
                accesses,
                Location::SystemControl(if form == InstructionForm::Tlbwi {
                    SystemControlRegister::Index
                } else {
                    SystemControlRegister::Random
                }),
                AccessOccurrence::Always,
            );
            for register in tlb_entry_registers() {
                read(
                    accesses,
                    Location::SystemControl(register),
                    AccessOccurrence::Always,
                );
            }
            write(
                accesses,
                Location::Implicit(ImplicitState::Tlb),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Vcallmsr => {
            read_vector_control(accesses, VectorControlRegister::CALL_ADDRESS_ZERO);
            write(
                accesses,
                Location::VectorState(VectorState::MicroExecution),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Vwaitq => read_vector_control(accesses, VectorControlRegister::QUOTIENT),
        _ => {}
    }
}

fn branch_accesses(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    if is_link_branch(form) {
        write_gpr(accesses, GeneralRegister::RA, 8, AccessOccurrence::Always);
    }
    match form {
        InstructionForm::Bc0f
        | InstructionForm::Bc0fl
        | InstructionForm::Bc0t
        | InstructionForm::Bc0tl => read(
            accesses,
            Location::Implicit(ImplicitState::Coprocessor0Condition),
            AccessOccurrence::Always,
        ),
        InstructionForm::Bc1f
        | InstructionForm::Bc1fl
        | InstructionForm::Bc1t
        | InstructionForm::Bc1tl => read(
            accesses,
            Location::FpuState(FpuState::Condition),
            AccessOccurrence::Always,
        ),
        InstructionForm::Bc2f
        | InstructionForm::Bc2fl
        | InstructionForm::Bc2t
        | InstructionForm::Bc2tl => read(
            accesses,
            Location::Implicit(ImplicitState::Coprocessor2Condition),
            AccessOccurrence::Always,
        ),
        _ => {}
    }
}

fn main_memory_accesses(
    form: InstructionForm,
    register: GeneralRegister,
    base: GeneralRegister,
    offset: i16,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let (load, width) = match form {
        InstructionForm::Lb | InstructionForm::Lbu => (true, MemoryWidth::Known(1)),
        InstructionForm::Lh | InstructionForm::Lhu => (true, MemoryWidth::Known(2)),
        InstructionForm::Lw | InstructionForm::Lwu => (true, MemoryWidth::Known(4)),
        InstructionForm::Lwl | InstructionForm::Lwr => (true, MemoryWidth::Merge(4)),
        InstructionForm::Ld => (true, MemoryWidth::Known(8)),
        InstructionForm::Ldl | InstructionForm::Ldr => (true, MemoryWidth::Merge(8)),
        InstructionForm::Lq => (true, MemoryWidth::Known(16)),
        InstructionForm::Sb => (false, MemoryWidth::Known(1)),
        InstructionForm::Sh => (false, MemoryWidth::Known(2)),
        InstructionForm::Sw => (false, MemoryWidth::Known(4)),
        InstructionForm::Swl | InstructionForm::Swr => (false, MemoryWidth::Merge(4)),
        InstructionForm::Sd => (false, MemoryWidth::Known(8)),
        InstructionForm::Sdl | InstructionForm::Sdr => (false, MemoryWidth::Merge(8)),
        InstructionForm::Sq => (false, MemoryWidth::Known(16)),
        _ => unreachable!(),
    };
    read_gpr(accesses, base, 8);
    let access = MemoryLocation {
        address: MemoryAddress { base, offset },
        width,
        selection: match form {
            InstructionForm::Lq | InstructionForm::Sq => ByteSelection::Aligned,
            InstructionForm::Lwl
            | InstructionForm::Swl
            | InstructionForm::Ldl
            | InstructionForm::Sdl => ByteSelection::Through { element_bytes: 1 },
            InstructionForm::Lwr
            | InstructionForm::Swr
            | InstructionForm::Ldr
            | InstructionForm::Sdr => ByteSelection::From { element_bytes: 1 },
            _ => ByteSelection::Contiguous,
        },
    };
    let memory = Location::Memory(access);
    if let MemoryWidth::Merge(width) = width {
        merge_input(accesses, register, access, width, load);
    }
    if load {
        read(accesses, memory, AccessOccurrence::Always);
        let bytes = if form == InstructionForm::Lq { 16 } else { 8 };
        write_gpr(accesses, register, bytes, AccessOccurrence::Always);
    } else {
        if let MemoryWidth::Known(bytes) = width {
            read_gpr(accesses, register, bytes);
        }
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
    );
}

// A left transfer uses the high end of the word or doubleword. A right
// transfer uses the low end. A load needs the complementary, retained bytes.
// LWR preserves bits 63..32 unless the sign bit is loaded (EE Core p. 83).
fn merge_input(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: GeneralRegister,
    access: MemoryLocation,
    width: u8,
    load: bool,
) {
    use AccessOccurrence::{Always, Conditional};
    if register == GeneralRegister::ZERO || register == access.address.base {
        // The address already reads the complete low doubleword.
        return;
    }
    let left = matches!(access.selection, ByteSelection::Through { .. });
    let mut input = |byte_offset, byte_len, occurrence| {
        read(
            accesses,
            Location::General(GeneralStorage {
                register,
                byte_offset,
                byte_len,
            }),
            occurrence,
        );
    };
    if access.address.base == GeneralRegister::ZERO {
        let n = access.bytes().offsets(0).expect("word or doubleword").len() as u8;
        if load {
            if n < width {
                if left {
                    input(0, width - n, Always);
                } else {
                    input(n, 8 - n, Always);
                }
            }
        } else {
            input(if left { width - n } else { 0 }, n, Always);
        }
    } else if load {
        if left {
            input(0, width - 1, Conditional);
        } else {
            input(1, 7, Conditional);
        }
    } else {
        input(if left { width - 1 } else { 0 }, 1, Always);
        input(if left { 0 } else { 1 }, width - 1, Conditional);
    }
}

fn floating_memory_accesses(
    form: InstructionForm,
    floating: FloatingRegister,
    base: GeneralRegister,
    offset: i16,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let load = form == InstructionForm::Lwc1;
    read_gpr(accesses, base, 8);
    let access = MemoryLocation {
        address: MemoryAddress { base, offset },
        width: MemoryWidth::Known(4),
        selection: ByteSelection::Contiguous,
    };
    let memory = Location::Memory(access);
    if load {
        read(accesses, memory, AccessOccurrence::Always);
        write_floating(accesses, floating);
    } else {
        read_floating(accesses, floating);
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
    );
}

fn vector_main_memory_accesses(
    form: InstructionForm,
    vector: VectorFloatingRegister,
    base: GeneralRegister,
    offset: i16,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let load = form == InstructionForm::Lqc2;
    read_gpr(accesses, base, 8);
    let access = MemoryLocation {
        address: MemoryAddress { base, offset },
        width: MemoryWidth::Known(16),
        selection: ByteSelection::Contiguous,
    };
    let memory = Location::Memory(access);
    if load {
        read(accesses, memory, AccessOccurrence::Always);
        write_vector(accesses, vector, VectorDestinationMask::XYZW);
    } else {
        read_vector(accesses, vector, VectorDestinationMask::XYZW);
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
    );
}

fn vector_integer_memory(
    store: bool,
    lanes: VectorDestinationMask,
    register: VectorIntegerRegister,
    base: VectorIntegerRegister,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    if lanes == VectorDestinationMask::NONE {
        return;
    }
    read_vector_integer(accesses, base);
    let memory = Location::VectorMemory(VectorMemoryLocation {
        address: VectorMemoryAddress {
            base,
            quadword_offset: 0,
        },
        lanes,
    });
    if store {
        read_vector_integer(accesses, register);
        write(accesses, memory, AccessOccurrence::Always);
    } else {
        read(accesses, memory, AccessOccurrence::Always);
        write_vector_integer(accesses, register);
    }
    if base.index() == 0 {
        add_vector_memory_references(references, 0, lanes, store);
    }
}

fn vector_local_memory_update(
    form: InstructionForm,
    lanes: VectorDestinationMask,
    vector: VectorFloatingRegister,
    base: VectorIntegerRegister,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let load = matches!(form, InstructionForm::Vlqd | InstructionForm::Vlqi);
    let decrement = matches!(form, InstructionForm::Vlqd | InstructionForm::Vsqd);
    read_vector_integer(accesses, base);
    if lanes == VectorDestinationMask::NONE {
        // Auto-update lies outside the per-field conditions.
        write_vector_integer(accesses, base);
        return;
    }
    let memory = Location::VectorMemory(VectorMemoryLocation {
        address: VectorMemoryAddress {
            base,
            quadword_offset: if decrement { -1 } else { 0 },
        },
        lanes,
    });
    if load {
        read(accesses, memory, AccessOccurrence::Always);
        write_vector(accesses, vector, lanes);
    } else {
        read_vector(accesses, vector, lanes);
        write(accesses, memory, AccessOccurrence::Always);
    }
    write_vector_integer(accesses, base);
    // The VU0 address map also contains VU1 registers (p. 18).
    // No modulo-4-KiB rule establishes an address for (--VI00).
    if base.index() == 0 && !decrement {
        add_vector_memory_references(references, 0, lanes, !load);
    }
}

fn vector_three_accesses(
    form: InstructionForm,
    lanes: VectorDestinationMask,
    destination: VectorFloatingRegister,
    left: VectorFloatingRegister,
    right: VectorFloatingRegister,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_vector(accesses, left, lanes);
    read_vector(accesses, right, lanes);
    vector_accumulator_input(form, lanes, accesses);
    write_vector(accesses, destination, lanes);
    vector_flags(form, accesses);
}

fn vector_scalar_input(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    if matches!(
        form,
        InstructionForm::VaddI
            | InstructionForm::VaddaI
            | InstructionForm::VmaddI
            | InstructionForm::VmaddaI
            | InstructionForm::VmaxI
            | InstructionForm::VminiI
            | InstructionForm::VmsubI
            | InstructionForm::VmsubaI
            | InstructionForm::VmulI
            | InstructionForm::VmulaI
            | InstructionForm::VsubI
            | InstructionForm::VsubaI
    ) {
        read_vector_control(accesses, VectorControlRegister::IMMEDIATE);
    }
    if matches!(
        form,
        InstructionForm::VaddQ
            | InstructionForm::VaddaQ
            | InstructionForm::VmaddQ
            | InstructionForm::VmaddaQ
            | InstructionForm::VmsubQ
            | InstructionForm::VmsubaQ
            | InstructionForm::VmulQ
            | InstructionForm::VmulaQ
            | InstructionForm::VsubQ
            | InstructionForm::VsubaQ
    ) {
        read_vector_control(accesses, VectorControlRegister::QUOTIENT);
    }
}

fn vector_accumulator_input(
    form: InstructionForm,
    lanes: VectorDestinationMask,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    if lanes == VectorDestinationMask::NONE {
        return;
    }
    if matches!(
        form,
        InstructionForm::Vmadd
            | InstructionForm::VmaddI
            | InstructionForm::VmaddQ
            | InstructionForm::VmaddBc
            | InstructionForm::Vmsub
            | InstructionForm::VmsubI
            | InstructionForm::VmsubQ
            | InstructionForm::VmsubBc
    ) {
        read(
            accesses,
            Location::VectorState(VectorState::Accumulator(lanes)),
            AccessOccurrence::Always,
        );
    }
}

fn vector_accumulator_update(
    form: InstructionForm,
    lanes: VectorDestinationMask,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    if lanes == VectorDestinationMask::NONE {
        return;
    }
    if matches!(
        form,
        InstructionForm::Vmadda
            | InstructionForm::VmaddaI
            | InstructionForm::VmaddaQ
            | InstructionForm::VmaddaBc
            | InstructionForm::Vmsuba
            | InstructionForm::VmsubaI
            | InstructionForm::VmsubaQ
            | InstructionForm::VmsubaBc
    ) {
        read(
            accesses,
            Location::VectorState(VectorState::Accumulator(lanes)),
            AccessOccurrence::Always,
        );
    }
    write(
        accesses,
        Location::VectorState(VectorState::Accumulator(lanes)),
        AccessOccurrence::Always,
    );
}

fn vector_flags(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    if vector_flag_form(form) {
        // VU §3.3.1. Inactive FMAC units clear their flags, so even a
        // partial arithmetic result replaces all sixteen MAC bits.
        write(
            accesses,
            Location::VectorState(VectorState::MacFlags(VectorDestinationMask::XYZW)),
            AccessOccurrence::Always,
        );
        update_vector_status(accesses);
    }
}

fn update_vector_status(accesses: &mut Vec<LocationAccess<Location>>) {
    // VU §3.3.2. Sticky flags accumulate prior results by logical OR.
    let status = Location::VectorState(VectorState::StatusFlags);
    read(accesses, status, AccessOccurrence::Always);
    write(accesses, status, AccessOccurrence::Always);
}

fn random_source_accesses(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    if form == InstructionForm::Vrxor {
        read_vector_control(accesses, VectorControlRegister::RANDOM);
    }
    write_vector_control(accesses, VectorControlRegister::RANDOM);
}

fn packed_product_accesses(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    use InstructionForm::*;
    match form {
        Pmaddh | Pmsubh => read_product_full(accesses),
        Pmadduw | Pmaddw | Pmsubw => LOW_WORDS.products(accesses, AccessKind::Read),
        // PHMADH and PHMSBH leave the other words undefined (pp. 210, 212).
        // They clobber both banks without consuming the old products.
        Phmadh | Phmsbh | Pmulth | Pmultuw | Pmultw => {}
        _ => return,
    }
    write_product_full(accesses, AccessOccurrence::Always);
}

fn general_destination_source(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    match form {
        InstructionForm::Mfhi => read_product_half(accesses, ProductRegister::Hi, false),
        InstructionForm::Mflo => read_product_half(accesses, ProductRegister::Lo, false),
        InstructionForm::Mfhi1 => read_product_half(accesses, ProductRegister::Hi, true),
        InstructionForm::Mflo1 => read_product_half(accesses, ProductRegister::Lo, true),
        InstructionForm::Mfsa => read(accesses, Location::ShiftAmount, AccessOccurrence::Always),
        InstructionForm::Pmfhi => read_product_register_full(accesses, ProductRegister::Hi),
        InstructionForm::Pmflo => read_product_register_full(accesses, ProductRegister::Lo),
        InstructionForm::PmfhlLh => LOW_HALFWORDS.products(accesses, AccessKind::Read),
        InstructionForm::PmfhlLw | InstructionForm::PmfhlSlw => {
            LOW_WORDS.products(accesses, AccessKind::Read)
        }
        InstructionForm::PmfhlSh => read_product_full(accesses),
        InstructionForm::PmfhlUw => Slices::repeated(4, 4, 8).products(accesses, AccessKind::Read),
        form => read(
            accesses,
            Location::Debug(debug_register(form).unwrap()),
            AccessOccurrence::Always,
        ),
    }
}

fn general_source_destination(form: InstructionForm, accesses: &mut Vec<LocationAccess<Location>>) {
    match form {
        InstructionForm::Mthi => write_product_half(
            accesses,
            ProductRegister::Hi,
            false,
            AccessOccurrence::Always,
        ),
        InstructionForm::Mtlo => write_product_half(
            accesses,
            ProductRegister::Lo,
            false,
            AccessOccurrence::Always,
        ),
        InstructionForm::Mthi1 => write_product_half(
            accesses,
            ProductRegister::Hi,
            true,
            AccessOccurrence::Always,
        ),
        InstructionForm::Mtlo1 => write_product_half(
            accesses,
            ProductRegister::Lo,
            true,
            AccessOccurrence::Always,
        ),
        InstructionForm::Mtsa => write(accesses, Location::ShiftAmount, AccessOccurrence::Always),
        InstructionForm::Pmthi => write(
            accesses,
            Location::Product(ProductStorage {
                register: ProductRegister::Hi,
                byte_offset: 0,
                byte_len: 16,
            }),
            AccessOccurrence::Always,
        ),
        InstructionForm::PmthlLw => LOW_WORDS.products(accesses, AccessKind::Write),
        InstructionForm::Pmtlo => write(
            accesses,
            Location::Product(ProductStorage {
                register: ProductRegister::Lo,
                byte_offset: 0,
                byte_len: 16,
            }),
            AccessOccurrence::Always,
        ),
        form => write(
            accesses,
            Location::Debug(debug_register(form).unwrap()),
            AccessOccurrence::Always,
        ),
    }
}

fn debug_register(form: InstructionForm) -> Option<DebugRegister> {
    Some(match form {
        InstructionForm::Mfbpc | InstructionForm::Mtbpc => DebugRegister::BreakpointControl,
        InstructionForm::Mfdab | InstructionForm::Mtdab => DebugRegister::DataAddress,
        InstructionForm::Mfdabm | InstructionForm::Mtdabm => DebugRegister::DataAddressMask,
        InstructionForm::Mfdvb | InstructionForm::Mtdvb => DebugRegister::DataValue,
        InstructionForm::Mfdvbm | InstructionForm::Mtdvbm => DebugRegister::DataValueMask,
        InstructionForm::Mfiab | InstructionForm::Mtiab => DebugRegister::InstructionAddress,
        InstructionForm::Mfiabm | InstructionForm::Mtiabm => DebugRegister::InstructionAddressMask,
        _ => return None,
    })
}

fn exception_state(accesses: &mut Vec<LocationAccess<Location>>, occurrence: AccessOccurrence) {
    for register in [SystemControlRegister::Status, SystemControlRegister::Cause] {
        // A level-one exception leaves the interrupt and level-two fields intact.
        read(accesses, Location::SystemControl(register), occurrence);
        write(accesses, Location::SystemControl(register), occurrence);
    }
    // Status.EXL protects the original EPC on nested exceptions.
    write(
        accesses,
        Location::SystemControl(SystemControlRegister::ExceptionProgramCounter),
        AccessOccurrence::Conditional,
    );
}

fn floating_flags(accesses: &mut Vec<LocationAccess<Location>>) {
    // EE Core User's Manual §8.3.2: Cause flags and cumulative
    // SI/SD/SO/SU share this location. Arithmetic cannot clear the latter.
    let flags = Location::FpuState(FpuState::ArithmeticFlags);
    read(accesses, flags, AccessOccurrence::Always);
    write(accesses, flags, AccessOccurrence::Always);
}

fn read_floating(accesses: &mut Vec<LocationAccess<Location>>, register: FloatingRegister) {
    read(
        accesses,
        Location::Floating(register),
        AccessOccurrence::Always,
    );
}

fn write_floating(accesses: &mut Vec<LocationAccess<Location>>, register: FloatingRegister) {
    write(
        accesses,
        Location::Floating(register),
        AccessOccurrence::Always,
    );
}

fn read_gpr(accesses: &mut Vec<LocationAccess<Location>>, register: GeneralRegister, byte_len: u8) {
    Slices::single(0, byte_len).read_gpr(accesses, register);
}

fn write_gpr(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: GeneralRegister,
    byte_len: u8,
    occurrence: AccessOccurrence,
) {
    if register != GeneralRegister::ZERO {
        write(
            accesses,
            Location::General(GeneralStorage {
                register,
                byte_offset: 0,
                byte_len,
            }),
            occurrence,
        );
    }
}

fn write_product_bank(
    accesses: &mut Vec<LocationAccess<Location>>,
    upper: bool,
    occurrence: AccessOccurrence,
) {
    for register in [ProductRegister::Hi, ProductRegister::Lo] {
        write_product_half(accesses, register, upper, occurrence);
    }
}

fn read_product_half(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: ProductRegister,
    upper: bool,
) {
    read(
        accesses,
        Location::Product(ProductStorage {
            register,
            byte_offset: if upper { 8 } else { 0 },
            byte_len: 8,
        }),
        AccessOccurrence::Always,
    );
}

fn write_product_half(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: ProductRegister,
    upper: bool,
    occurrence: AccessOccurrence,
) {
    write(
        accesses,
        Location::Product(ProductStorage {
            register,
            byte_offset: if upper { 8 } else { 0 },
            byte_len: 8,
        }),
        occurrence,
    );
}

fn read_product_full(accesses: &mut Vec<LocationAccess<Location>>) {
    for register in [ProductRegister::Hi, ProductRegister::Lo] {
        read_product_register_full(accesses, register);
    }
}

fn read_product_register_full(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: ProductRegister,
) {
    read(
        accesses,
        Location::Product(ProductStorage {
            register,
            byte_offset: 0,
            byte_len: 16,
        }),
        AccessOccurrence::Always,
    );
}

fn write_product_full(accesses: &mut Vec<LocationAccess<Location>>, occurrence: AccessOccurrence) {
    for register in [ProductRegister::Hi, ProductRegister::Lo] {
        write(
            accesses,
            Location::Product(ProductStorage {
                register,
                byte_offset: 0,
                byte_len: 16,
            }),
            occurrence,
        );
    }
}

fn read_vector(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorFloatingRegister,
    lanes: VectorDestinationMask,
) {
    if register.index() != 0 && lanes != VectorDestinationMask::NONE {
        read(
            accesses,
            Location::VectorFloating { register, lanes },
            AccessOccurrence::Always,
        );
    }
}

fn write_vector(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorFloatingRegister,
    lanes: VectorDestinationMask,
) {
    if register.index() != 0 && lanes != VectorDestinationMask::NONE {
        write(
            accesses,
            Location::VectorFloating { register, lanes },
            AccessOccurrence::Always,
        );
    }
}

fn read_vector_integer(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorIntegerRegister,
) {
    if register.index() != 0 {
        read(
            accesses,
            Location::VectorInteger(register),
            AccessOccurrence::Always,
        );
    }
}

fn write_vector_integer(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorIntegerRegister,
) {
    if register.index() != 0 {
        write(
            accesses,
            Location::VectorInteger(register),
            AccessOccurrence::Always,
        );
    }
}

fn read_vector_control(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorControlRegister,
) {
    if register.index() != 0 {
        read(
            accesses,
            Location::VectorControl(register),
            AccessOccurrence::Always,
        );
    }
}

fn write_vector_control(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorControlRegister,
) {
    if register.index() != 0 {
        write(
            accesses,
            Location::VectorControl(register),
            AccessOccurrence::Always,
        );
    }
}

fn lane_mask(lane: VectorLane) -> VectorDestinationMask {
    VectorDestinationMask::new(lane.destination_bits()).unwrap()
}

fn add_vector_memory_references(
    references: &mut Vec<StaticReference<Reference>>,
    quadword_address: u32,
    lanes: VectorDestinationMask,
    store: bool,
) {
    for lane in [VectorLane::X, VectorLane::Y, VectorLane::Z, VectorLane::W] {
        if lanes.bits() & lane.destination_bits() != 0 {
            add_reference(
                references,
                StaticReference {
                    target: Reference::VectorMemory {
                        address: quadword_address + u32::from(lane.field()) * 4,
                        byte_len: 4,
                    },
                    kind: if store {
                        ReferenceKind::Write
                    } else {
                        ReferenceKind::Read
                    },
                    occurrence: AccessOccurrence::Always,
                },
            );
        }
    }
}

// EE Core User's Manual §3.2. No field of Cause is writable through
// MTC0 on the EE. A Compare write clears the timer interrupt in IP7.
fn write_system_control(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: SystemControlRegister,
) {
    use SystemControlRegister::*;
    if matches!(
        register,
        Random | BadVirtualAddress | Cause | ProcessorRevision
    ) {
        return;
    }
    if register == Context {
        // BadVPN2 is read-only; only PTEBase is replaced.
        read(
            accesses,
            Location::SystemControl(Context),
            AccessOccurrence::Always,
        );
    }
    write(
        accesses,
        system_control_location(register),
        AccessOccurrence::Always,
    );
    let implicit = match register {
        Wired => Random,
        Compare => {
            // Acknowledge IP7 without replacing other Cause fields.
            read(
                accesses,
                Location::SystemControl(Cause),
                AccessOccurrence::Always,
            );
            Cause
        }
        _ => return,
    };
    write(
        accesses,
        Location::SystemControl(implicit),
        AccessOccurrence::Always,
    );
}

fn tlb_entry_registers() -> [SystemControlRegister; 4] {
    [
        SystemControlRegister::PageMask,
        SystemControlRegister::EntryHigh,
        SystemControlRegister::EntryLow0,
        SystemControlRegister::EntryLow1,
    ]
}

fn is_scalar_three_general(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Add
            | InstructionForm::Addu
            | InstructionForm::And
            | InstructionForm::Dadd
            | InstructionForm::Daddu
            | InstructionForm::Dsub
            | InstructionForm::Dsubu
            | InstructionForm::Nor
            | InstructionForm::Or
            | InstructionForm::Slt
            | InstructionForm::Sltu
            | InstructionForm::Sub
            | InstructionForm::Subu
            | InstructionForm::Xor
    )
}

fn trap_predicate(instruction: &Instruction) -> Option<bool> {
    use InstructionForm::*;
    match (instruction.form(), instruction.operands()) {
        (form, Operands::TrapGeneral { left, right, .. }) if left == right => {
            Some(matches!(form, Teq | Tge | Tgeu))
        }
        (
            form @ (Tgeu | Tltu),
            Operands::TrapGeneral {
                right: GeneralRegister::ZERO,
                ..
            },
        )
        | (form @ (Tgeiu | Tltiu), Operands::TrapImmediate { immediate: 0, .. }) => {
            Some(matches!(form, Tgeu | Tgeiu))
        }
        (
            form,
            Operands::TrapImmediate {
                source: GeneralRegister::ZERO,
                immediate,
            },
        ) => {
            // Sign extension preserves zero and makes every negative
            // immediate strictly positive under unsigned comparison.
            Some(match form {
                Teqi | Tgeiu => *immediate == 0,
                Tnei | Tltiu => *immediate != 0,
                Tgei => *immediate <= 0,
                Tlti => *immediate > 0,
                _ => unreachable!("integer trap immediate"),
            })
        }
        _ => None,
    }
}

fn may_overflow(instruction: &Instruction) -> bool {
    use GeneralRegister as R;
    use InstructionForm::*;
    match (instruction.form(), instruction.operands()) {
        (Add | Dadd, Operands::ThreeGeneral { left, right, .. }) => {
            *left != R::ZERO && *right != R::ZERO
        }
        (Sub | Dsub, Operands::ThreeGeneral { left, right, .. }) => {
            *right != R::ZERO && left != right
        }
        (
            Addi | Daddi,
            Operands::SignedImmediate {
                source, immediate, ..
            },
        ) => *source != R::ZERO && *immediate != 0,
        _ => false,
    }
}

fn is_link_branch(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Bgezal
            | InstructionForm::Bgezall
            | InstructionForm::Bltzal
            | InstructionForm::Bltzall
    )
}

fn is_likely_branch(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Beql
            | InstructionForm::Bgezall
            | InstructionForm::Bgezl
            | InstructionForm::Bgtzl
            | InstructionForm::Blezl
            | InstructionForm::Bltzall
            | InstructionForm::Bltzl
            | InstructionForm::Bnel
            | InstructionForm::Bc0fl
            | InstructionForm::Bc0tl
            | InstructionForm::Bc1fl
            | InstructionForm::Bc1tl
            | InstructionForm::Bc2fl
            | InstructionForm::Bc2tl
    )
}

fn vector_flag_form(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Vadd
            | InstructionForm::VaddI
            | InstructionForm::VaddQ
            | InstructionForm::VaddBc
            | InstructionForm::Vadda
            | InstructionForm::VaddaI
            | InstructionForm::VaddaQ
            | InstructionForm::VaddaBc
            | InstructionForm::Vmadd
            | InstructionForm::VmaddI
            | InstructionForm::VmaddQ
            | InstructionForm::VmaddBc
            | InstructionForm::Vmadda
            | InstructionForm::VmaddaI
            | InstructionForm::VmaddaQ
            | InstructionForm::VmaddaBc
            | InstructionForm::Vmsub
            | InstructionForm::VmsubI
            | InstructionForm::VmsubQ
            | InstructionForm::VmsubBc
            | InstructionForm::Vmsuba
            | InstructionForm::VmsubaI
            | InstructionForm::VmsubaQ
            | InstructionForm::VmsubaBc
            | InstructionForm::Vmul
            | InstructionForm::VmulI
            | InstructionForm::VmulQ
            | InstructionForm::VmulBc
            | InstructionForm::Vmula
            | InstructionForm::VmulaI
            | InstructionForm::VmulaQ
            | InstructionForm::VmulaBc
            | InstructionForm::Vopmula
            | InstructionForm::Vopmsub
            | InstructionForm::Vsub
            | InstructionForm::VsubI
            | InstructionForm::VsubQ
            | InstructionForm::VsubBc
            | InstructionForm::Vsuba
            | InstructionForm::VsubaI
            | InstructionForm::VsubaQ
            | InstructionForm::VsubaBc
    )
}

fn width_bytes(width: MemoryWidth) -> u8 {
    match width {
        MemoryWidth::Known(bytes) | MemoryWidth::Merge(bytes) => bytes,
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
                target: Reference::Address(offset as i32 as u32),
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
) {
    if access.address.base == GeneralRegister::ZERO
        && let Some(target) = access.resolve(0)
    {
        add_reference(
            references,
            StaticReference {
                target,
                kind,
                occurrence: AccessOccurrence::Always,
            },
        );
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

// MFC0 and MTC0 have zero in the low eleven bits. For rd=24 or
// rd=25 this selects BPC or the performance event specifier.
fn system_control_location(register: SystemControlRegister) -> Location {
    match register {
        SystemControlRegister::Debug => Location::Debug(DebugRegister::BreakpointControl),
        SystemControlRegister::Performance => Location::PerformanceControl,
        _ => Location::SystemControl(register),
    }
}

pub(crate) fn storage_relation(left: &Location, right: &Location) -> StorageRelation {
    use StorageRelation::*;
    if left == right {
        return Same;
    }
    match (left, right) {
        (Location::SystemControl(reg), other) | (other, Location::SystemControl(reg))
            if system_control_location(*reg) == *other =>
        {
            Same
        }
        (Location::General(left), Location::General(right)) if left.register == right.register => {
            range_relation(
                left.byte_offset,
                left.byte_len,
                right.byte_offset,
                right.byte_len,
            )
        }
        (Location::General(_), Location::General(_)) => Disjoint,
        (Location::Product(left), Location::Product(right)) if left.register == right.register => {
            range_relation(
                left.byte_offset,
                left.byte_len,
                right.byte_offset,
                right.byte_len,
            )
        }
        (Location::Product(_), Location::Product(_)) => Disjoint,
        (
            Location::FloatingControl(FloatingControlRegister::ControlStatus),
            Location::FpuState(_),
        )
        | (
            Location::FpuState(_),
            Location::FloatingControl(FloatingControlRegister::ControlStatus),
        ) => Overlapping,
        (
            Location::VectorFloating {
                register: left_register,
                lanes: left_lanes,
            },
            Location::VectorFloating {
                register: right_register,
                lanes: right_lanes,
            },
        ) if left_register == right_register => lane_relation(*left_lanes, *right_lanes),
        (Location::VectorFloating { .. }, Location::VectorFloating { .. }) => Disjoint,
        (
            Location::VectorState(VectorState::Accumulator(left)),
            Location::VectorState(VectorState::Accumulator(right)),
        )
        | (
            Location::VectorState(VectorState::MacFlags(left)),
            Location::VectorState(VectorState::MacFlags(right)),
        ) => lane_relation(*left, *right),
        (Location::VectorInteger(integer), Location::VectorControl(control))
        | (Location::VectorControl(control), Location::VectorInteger(integer))
            if integer.index() == control.index() =>
        {
            Same
        }
        // VU §§5.1.2–5.1.3. The upper zero padding is not storage.
        (Location::VectorControl(control), Location::VectorState(flags))
        | (Location::VectorState(flags), Location::VectorControl(control)) => {
            match (*control, *flags) {
                (VectorControlRegister::STATUS, VectorState::StatusFlags)
                | (VectorControlRegister::CLIPPING, VectorState::ClippingFlags)
                | (
                    VectorControlRegister::MAC,
                    VectorState::MacFlags(VectorDestinationMask::XYZW),
                ) => Same,
                (VectorControlRegister::MAC, VectorState::MacFlags(fields)) => {
                    lane_relation(VectorDestinationMask::XYZW, fields)
                }
                _ => Disjoint,
            }
        }
        (Location::Memory(left), Location::Memory(right)) => left.relation(*right),
        (Location::VectorMemory(left), Location::VectorMemory(right)) => {
            if left.address == right.address {
                lane_relation(left.lanes, right.lanes)
            } else {
                Unknown
            }
        }
        _ => Disjoint,
    }
}

fn range_relation(
    left_offset: u8,
    left_len: u8,
    right_offset: u8,
    right_len: u8,
) -> StorageRelation {
    let left_end = u16::from(left_offset) + u16::from(left_len);
    let right_end = u16::from(right_offset) + u16::from(right_len);
    if u16::from(left_offset) < right_end && u16::from(right_offset) < left_end {
        StorageRelation::Overlapping
    } else {
        StorageRelation::Disjoint
    }
}

fn lane_relation(left: VectorDestinationMask, right: VectorDestinationMask) -> StorageRelation {
    if left.bits() & right.bits() == 0 {
        StorageRelation::Disjoint
    } else {
        StorageRelation::Overlapping
    }
}

impl typed_isa_core::StaticSemantics for crate::R5900 {
    type AnalysisPoint = AnalysisPoint;
    type IndirectTarget = IndirectTarget;
    type Boundary = Boundary;
    type Location = Location;
    type Reference = Reference;
    type SemanticError = SemanticError;

    fn semantics(
        instruction: &Self::Instruction,
        at: &Self::AnalysisPoint,
    ) -> Result<InstructionSemantics, Self::SemanticError> {
        semantics(instruction, *at)
    }

    fn refine_delay_slot(
        transfer: &Instruction,
        slot: &Instruction,
        at: &AnalysisPoint,
        _: &mut InstructionSemantics,
    ) -> Result<(), SemanticError> {
        validate_slot(transfer, slot, at.location)
    }

    fn storage_relation(left: &Self::Location, right: &Self::Location) -> StorageRelation {
        storage_relation(left, right)
    }
}
