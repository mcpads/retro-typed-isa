//! Complete static meaning for the Sony Allegrex profile.

#[cfg(kani)]
mod effects;
pub(crate) mod slot;
mod vfpu_storage;

use typed_isa_core::{
    AccessKind, AccessOccurrence, ByteSelection, ControlAction, ControlBoundary, ControlTarget,
    DelaySlot, DelaySlotExecution, LocationAccess, ReferenceKind, RelativeBytes, StaticReference,
    StorageRelation,
};

use crate::{
    AccumulateOperation, Allegrex, BitFieldOperation, DestinationPrefixLane, DestinationSaturation,
    EncodeError, FloatingControlRegister, FloatingRegister, GeneralRegister, Instruction,
    MatrixRegister, MemoryOperation, SourcePrefixLane, SourcePrefixValue, SpecialRegister,
    SystemControlRegister, VectorComponent, VectorRegister, VectorSize, VfpuConditionBit,
    VfpuControlRegister, VfpuInstruction, VfpuOperands, VfpuOperation, VfpuPrefixUse,
};

/// Known or conservatively unresolved state of one VFPU source prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourcePrefixState {
    /// No pending source transformation; components use identity selection.
    Inactive,
    /// The pending per-lane source transformation.
    Known([SourcePrefixLane; 4]),
    /// A control-register write made the pending transformation unavailable.
    Unknown,
}

/// Known or conservatively unresolved state of the VFPU destination prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DestinationPrefixState {
    /// No pending destination saturation or write mask.
    Inactive,
    /// The pending per-lane destination transformation.
    Known([DestinationPrefixLane; 4]),
    /// A control-register write made the pending transformation unavailable.
    Unknown,
}

/// VFPU prefix context required to identify source and destination lane effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VfpuPrefixState {
    /// Prefix applied to the first vector source.
    pub source: SourcePrefixState,
    /// Prefix applied to the second vector source.
    pub target: SourcePrefixState,
    /// Prefix applied to vector destinations.
    pub destination: DestinationPrefixState,
}

impl VfpuPrefixState {
    /// Constructs the known state with no pending prefixes.
    pub const fn inactive() -> Self {
        Self {
            source: SourcePrefixState::Inactive,
            target: SourcePrefixState::Inactive,
            destination: DestinationPrefixState::Inactive,
        }
    }

    /// Constructs a conservative state when all pending prefixes are unavailable.
    pub const fn unknown() -> Self {
        Self {
            source: SourcePrefixState::Unknown,
            target: SourcePrefixState::Unknown,
            destination: DestinationPrefixState::Unknown,
        }
    }
}

/// Placed Allegrex instruction used by static analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnalysisPoint {
    /// 32-bit virtual instruction address.
    pub location: crate::CodeLocation,
    /// Pending VFPU prefixes needed for sound vector-lane effects.
    pub prefixes: VfpuPrefixState,
}

impl AnalysisPoint {
    /// Constructs a placed Allegrex instruction.
    pub const fn new(location: crate::CodeLocation, prefixes: VfpuPrefixState) -> Self {
        Self { location, prefixes }
    }
}

/// Runtime-derived Allegrex control destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndirectTarget {
    /// Address held in one general-purpose register.
    Register(GeneralRegister),
    /// Address recovered from CP0 exception state by `eret`.
    ExceptionReturn,
    /// Processor-defined general exception vector.
    GeneralExceptionVector,
}

/// Synchronous Allegrex trap kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// `syscall` with its code field.
    SystemCall(u32),
    /// `break` with its code field.
    Breakpoint(u32),
}

/// One FPU control/status subfield.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FpuState {
    /// Rounding-mode field.
    RoundingMode,
    /// Arithmetic cause, flag, and enable state.
    ExceptionState,
    /// Condition bit consumed by BC1 and written by comparisons.
    Condition,
}

/// Stable processor state not represented by an explicit operand register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImplicitState {
    /// HI multiply/divide result register.
    Hi,
    /// LO multiply/divide result register.
    Lo,
    /// LLbit and linked-address reservation.
    LoadLinkedReservation,
    /// Cache state selected by a CACHE operation.
    Cache(u8),
    /// Ordering effect established by synchronization.
    MemoryOrdering,
}

/// Symbolic effective address of one Allegrex data access.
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
    /// Left/right merge into an existing register view.
    Merge(u8),
}

/// Symbolic Allegrex memory storage.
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

/// Allegrex architectural storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// One 32-bit general-purpose register.
    GeneralRegister(GeneralRegister),
    /// HI or LO special register.
    SpecialRegister(SpecialRegister),
    /// One CP0 register selector.
    SystemControl(SystemControlRegister),
    /// One scalar FPU register.
    FloatingRegister(FloatingRegister),
    /// One FPU control register.
    FloatingControl(FloatingControlRegister),
    /// One FPU control/status subfield.
    FpuState(FpuState),
    /// One typed VFPU vector view.
    VfpuVector {
        /// Encoded vector view.
        register: VectorRegister,
        /// Lane count of the view.
        size: VectorSize,
    },
    /// One component within a typed VFPU vector view.
    VfpuVectorLane {
        /// Encoded vector view.
        register: VectorRegister,
        /// Lane count that determines the encoded view.
        size: VectorSize,
        /// Selected component within that view.
        component: VectorComponent,
    },
    /// One typed VFPU matrix view.
    VfpuMatrix {
        /// Encoded matrix view.
        register: MatrixRegister,
        /// Row and column count of the view.
        size: VectorSize,
    },
    /// One VFPU control register.
    VfpuControl(VfpuControlRegister),
    /// One bit within the VFPU condition control register (0 through 5).
    VfpuCondition(VfpuConditionBit),
    /// Stable implicit state.
    Implicit(ImplicitState),
    /// Symbolic memory storage.
    Memory(MemoryLocation),
}

/// Statically resolved Allegrex address reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Memory range whose base is the constant-zero register.
    Memory {
        /// First referenced virtual byte address.
        address: u32,
        /// Number of bytes actually transferred.
        byte_len: u8,
    },
    /// Statically formed address without a claimed data transfer.
    Address(u32),
}

/// Failure to form sound Allegrex static facts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SemanticError {
    /// No transfer direction is specified for this COP0 status selector.
    #[error("unavailable or unspecified Allegrex CP0 status register {register:?}")]
    UnspecifiedSystemControl {
        /// Five-bit rd field of MFC0 or MTC0.
        register: SystemControlRegister,
    },
    /// A link would overwrite the register supplying the jump or branch input.
    #[error("link and source registers coincide at {register:?}")]
    AliasedLink {
        /// Register selected for both operands.
        register: GeneralRegister,
    },
    /// A branch or jump occupies another transfer's delay slot.
    #[error("control transfer in a delay slot")]
    TransferInDelaySlot,
    /// A BC1 delay slot changes FCR31 with CTC1.
    #[error("CTC1 in the delay slot of a floating-point branch")]
    FloatingControlInBranchSlot,
    /// A link instruction's delay slot may change a protected register.
    #[error("delay slot can write protected register {register:?}")]
    DelaySlotWrite {
        /// Link register or the JALR source.
        register: GeneralRegister,
    },
    /// The typed instruction is not encodable by the exact profile.
    #[error(transparent)]
    Encode(#[from] EncodeError),
    /// VCMOVT/F selector 7 has an encoding but no specified move rule.
    #[error("unspecified VFPU conditional move selector 7")]
    UnspecifiedMoveCondition,
    /// BVF/T(L) directly select a bit of the six-bit VFPU_CC register.
    #[error("VFPU branch selector {selector} has no corresponding condition bit")]
    UnspecifiedBranchCondition {
        /// Encoded three-bit selector, 6 or 7.
        selector: u8,
    },
    /// VHTFM2.P, VHTFM3.T and VHTFM4.Q cannot target registers 64 through 127.
    #[error("prohibited destination {destination:?} for {operation:?}")]
    InvalidVhtfmDestination {
        /// Homogeneous transform with a restricted destination.
        operation: VfpuOperation,
        /// Seven-bit destination register.
        destination: VectorRegister,
    },
    /// A repeat instruction writes elements that it also uses as input.
    #[error("{operation:?} forbids the overlap of {destination:?} with {input:?}")]
    VfpuRepeatOverlap {
        /// Repeat operation whose operand constraint failed.
        operation: VfpuOperation,
        /// Named output view before any write masking.
        destination: Location,
        /// Conflicting named source or target view.
        input: Location,
    },
    /// No physical register mapping is available for the required overlap check.
    #[error("cannot resolve {view:?} for the {operation:?} repeat operand check")]
    UnresolvedVfpuRepeatView {
        /// Repeat operation that needs the view.
        operation: VfpuOperation,
        /// Unsupported register selector and shape.
        view: Location,
    },
    /// A pending VFPU prefix cannot be proven valid for this operation and size.
    #[error("{control:?} prefix state is not valid for {operation:?} with vector size {size:?}")]
    ProhibitedPrefix {
        /// Instruction operation whose prefix use is undefined.
        operation: VfpuOperation,
        /// Instruction vector size, when the form has one.
        size: Option<VectorSize>,
        /// Prefix stack whose pending contents violate the form rule.
        control: VfpuControlRegister,
    },
}

/// Shared control-flow result specialized with Allegrex vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<AnalysisPoint, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with Allegrex vocabulary.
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
    validate_static_operands(instruction)?;

    if let Instruction::Vfpu(instruction) = instruction {
        validate_prefixes(instruction, at.prefixes)?;
    }
    let next = successor(instruction, at, at.location.wrapping_add(4));
    // A control transfer cannot state the prefix effects of its as-yet
    // unanalyzed delay-slot instruction. Sequence analysis may refine this
    // context after composing the delay-slot semantics.
    let after_slot = AnalysisPoint::new(at.location.wrapping_add(8), VfpuPrefixState::unknown());
    let mut accesses = Vec::new();
    let mut references = Vec::new();
    instruction_accesses(instruction, at, &mut accesses, &mut references)?;
    Ok(InstructionSemantics {
        control_flow: control_flow(instruction, next, after_slot),
        location_accesses: accesses,
        static_references: references,
    })
}

fn validate_static_operands(instruction: &Instruction) -> Result<(), SemanticError> {
    match instruction {
        // VFPU User's Manual §2.6, Instruction Manual pp. 11–14 and
        // 58–73. Only VCMOV has a special meaning for selector 6.
        Instruction::Vfpu(instruction) => match instruction.operands() {
            VfpuOperands::Branch { condition, .. } if !condition.is_condition_bit() => {
                Err(SemanticError::UnspecifiedBranchCondition {
                    selector: condition.index(),
                })
            }
            VfpuOperands::ConditionalMove { condition, .. } if condition.index() == 7 => {
                Err(SemanticError::UnspecifiedMoveCondition)
            }
            _ => vfpu_storage::validate_repeat(instruction),
        },
        Instruction::JumpRegister {
            source,
            link: Some(rd),
        } if source == rd => Err(SemanticError::AliasedLink { register: *source }),
        Instruction::SignBranch {
            source: GeneralRegister::RA,
            link: true,
            ..
        } => Err(SemanticError::AliasedLink {
            register: GeneralRegister::RA,
        }),
        _ => Ok(()),
    }
}

// Assembly checks only the direct action. Unknown VFPU prefixes cannot prove
// storage-effect legality for every form, but do not select direct destinations.
pub(crate) fn assembly_control_flow(
    instruction: &Instruction,
    location: crate::CodeLocation,
) -> Result<ControlFlow, SemanticError> {
    validate_static_operands(instruction)?;
    let next = AnalysisPoint::new(location.wrapping_add(4), VfpuPrefixState::unknown());
    let after_slot = AnalysisPoint::new(location.wrapping_add(8), VfpuPrefixState::unknown());
    Ok(control_flow(instruction, next, after_slot))
}

fn successor(
    instruction: &Instruction,
    mut at: AnalysisPoint,
    location: crate::CodeLocation,
) -> AnalysisPoint {
    at.location = location;
    let Instruction::Vfpu(instruction) = instruction else {
        return at;
    };

    if consumes_prefixes(instruction) {
        at.prefixes = VfpuPrefixState::inactive();
    }

    match instruction.operands() {
        VfpuOperands::SourcePrefix { lanes } => {
            if instruction.form().operation() == VfpuOperation::SourcePrefix {
                at.prefixes.source = SourcePrefixState::Known(*lanes);
            } else {
                at.prefixes.target = SourcePrefixState::Known(*lanes);
            }
        }
        VfpuOperands::DestinationPrefix { lanes } => {
            at.prefixes.destination = DestinationPrefixState::Known(*lanes);
        }
        VfpuOperands::GeneralAndControl { control, .. }
            if instruction.form().operation() == VfpuOperation::MoveToControl =>
        {
            set_unknown_prefix(&mut at.prefixes, *control);
        }
        VfpuOperands::ControlAndVector { control, .. }
            if instruction.form().operation() == VfpuOperation::MoveToVfpuControl =>
        {
            set_unknown_prefix(&mut at.prefixes, *control);
        }
        _ => {}
    }
    at
}

fn set_unknown_prefix(prefixes: &mut VfpuPrefixState, control: VfpuControlRegister) {
    match control {
        VfpuControlRegister::SourcePrefix => prefixes.source = SourcePrefixState::Unknown,
        VfpuControlRegister::TargetPrefix => prefixes.target = SourcePrefixState::Unknown,
        VfpuControlRegister::DestinationPrefix => {
            prefixes.destination = DestinationPrefixState::Unknown;
        }
        _ => {}
    }
}

fn consumes_prefixes(instruction: &VfpuInstruction) -> bool {
    matches!(
        instruction.operands(),
        VfpuOperands::ThreeVectors { .. }
            | VfpuOperands::TwoVectors { .. }
            | VfpuOperands::ConditionalMove { .. }
            | VfpuOperands::Compare { .. }
            | VfpuOperands::Constant { .. }
            | VfpuOperands::ImmediateAndTwoVectors { .. }
            | VfpuOperands::VectorImmediate16 { .. }
            | VfpuOperands::DestinationVector { .. }
            | VfpuOperands::ThreeMatrices { .. }
            | VfpuOperands::TwoMatrices { .. }
            | VfpuOperands::DestinationMatrix { .. }
            | VfpuOperands::MatrixScale { .. }
            | VfpuOperands::MatrixVectorTransform { .. }
            | VfpuOperands::Immediate8AndTwoVectors { .. }
    )
}

fn comparison_sources(condition: crate::VfpuCompareCondition) -> (bool, bool) {
    use crate::VfpuCompareCondition::*;
    match condition {
        AlwaysFalse | AlwaysTrue => (false, false),
        Equal | LessThan | LessThanOrEqual | NotEqual | GreaterThanOrEqual | GreaterThan => {
            (true, true)
        }
        EqualZero
        | EqualNan
        | EqualInfinity
        | EqualInfinityOrNan
        | NotEqualZero
        | NotEqualNan
        | NotEqualInfinity
        | NotEqualInfinityAndNotNan => (true, false),
    }
}

fn validate_prefixes(
    instruction: &VfpuInstruction,
    prefixes: VfpuPrefixState,
) -> Result<(), SemanticError> {
    let form = instruction.form();
    let rules = form.prefix_rules();
    let (source, target) = match instruction.operands() {
        VfpuOperands::Compare { condition, .. } => comparison_sources(*condition),
        _ => (true, true),
    };
    if source {
        validate_source_prefix(
            form,
            VfpuControlRegister::SourcePrefix,
            prefixes.source,
            rules.source,
        )?;
    }
    if target {
        validate_source_prefix(
            form,
            VfpuControlRegister::TargetPrefix,
            prefixes.target,
            rules.target,
        )?;
    }
    validate_destination_prefix(form, prefixes.destination, rules.destination)
}

fn validate_source_prefix(
    form: crate::VfpuForm,
    control: VfpuControlRegister,
    state: SourcePrefixState,
    rule: VfpuPrefixUse,
) -> Result<(), SemanticError> {
    let size = form.size().unwrap_or(VectorSize::Single);
    let valid = match (state, rule) {
        (SourcePrefixState::Inactive, _) => true,
        (_, VfpuPrefixUse::Prohibited) => false,
        (SourcePrefixState::Unknown, VfpuPrefixUse::OnlySwizzle) => false,
        (SourcePrefixState::Unknown, VfpuPrefixUse::Valid) => size == VectorSize::Quad,
        (SourcePrefixState::Known(lanes), VfpuPrefixUse::Valid | VfpuPrefixUse::OnlySwizzle) => {
            // PSPDEV VFPU input prefixes. A constant reuses the selector bits.
            // Only live positions index the input, including for identity .xyzw.
            let active = active_components(size);
            let in_range = lanes[..active.len()].iter().all(|lane| match lane.value {
                SourcePrefixValue::Component { component, .. } => active.contains(&component),
                SourcePrefixValue::Constant(_) => true,
            });
            in_range
                && (rule == VfpuPrefixUse::Valid
                    || lanes.iter().all(|lane| {
                        !lane.negate
                            && matches!(
                                lane.value,
                                SourcePrefixValue::Component {
                                    absolute: false,
                                    ..
                                }
                            )
                    }))
        }
        _ => true,
    };
    if valid {
        Ok(())
    } else {
        Err(prohibited_prefix(form, control))
    }
}

fn validate_destination_prefix(
    form: crate::VfpuForm,
    state: DestinationPrefixState,
    rule: VfpuPrefixUse,
) -> Result<(), SemanticError> {
    let valid = match (state, rule) {
        (DestinationPrefixState::Inactive, _) => true,
        (_, VfpuPrefixUse::Prohibited) => false,
        (DestinationPrefixState::Unknown, VfpuPrefixUse::OnlyWriteMask) => false,
        (DestinationPrefixState::Known(lanes), VfpuPrefixUse::OnlyWriteMask) => lanes
            .iter()
            .all(|lane| lane.saturation == DestinationSaturation::None),
        _ => true,
    };
    if valid {
        Ok(())
    } else {
        Err(prohibited_prefix(
            form,
            VfpuControlRegister::DestinationPrefix,
        ))
    }
}

fn prohibited_prefix(form: crate::VfpuForm, control: VfpuControlRegister) -> SemanticError {
    SemanticError::ProhibitedPrefix {
        operation: form.operation(),
        size: form.size(),
        control,
    }
}

fn with_location(point: AnalysisPoint, location: crate::CodeLocation) -> AnalysisPoint {
    AnalysisPoint { location, ..point }
}

fn control_flow(
    instruction: &Instruction,
    next: AnalysisPoint,
    after_slot: AnalysisPoint,
) -> ControlFlow {
    match instruction {
        Instruction::EqualityBranch { likely, target, .. }
        | Instruction::SignBranch { likely, target, .. }
        | Instruction::FloatingBranch { likely, target, .. } => {
            branch_flow(instruction, *target, *likely, next, after_slot)
        }
        Instruction::Jump { link, target } => ControlFlow::delayed_jump(
            ControlTarget::Direct(with_location(after_slot, *target)),
            link.then_some(after_slot),
            next,
        ),
        Instruction::JumpRegister { source, link } => {
            let target = if *source == GeneralRegister::ZERO {
                ControlTarget::Direct(with_location(after_slot, 0))
            } else {
                ControlTarget::Indirect(IndirectTarget::Register(*source))
            };
            let linked = link.is_some_and(|r| r != GeneralRegister::ZERO);
            ControlFlow::delayed_jump(target, linked.then_some(after_slot), next)
        }
        Instruction::SystemCall { code } => trap_flow(Boundary::SystemCall(*code)),
        Instruction::Break { code } => trap_flow(Boundary::Breakpoint(*code)),
        Instruction::ExceptionReturn => ControlFlow {
            action: ControlAction::ExceptionReturn {
                target: IndirectTarget::ExceptionReturn,
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Vfpu(vfpu)
            if matches!(
                vfpu.form().operation(),
                VfpuOperation::BranchFalse
                    | VfpuOperation::BranchFalseLikely
                    | VfpuOperation::BranchTrue
                    | VfpuOperation::BranchTrueLikely
            ) =>
        {
            let VfpuOperands::Branch { target, .. } = vfpu.operands() else {
                unreachable!()
            };
            let likely = matches!(
                vfpu.form().operation(),
                VfpuOperation::BranchFalseLikely | VfpuOperation::BranchTrueLikely
            );
            branch_flow(instruction, *target, likely, next, after_slot)
        }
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

fn branch_flow(
    instruction: &Instruction,
    target: u32,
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
    // On a likely branch only the taken path can consume a prefix.
    let fallthrough = if likely {
        with_location(next, after_slot.location)
    } else {
        after_slot
    };
    ControlFlow::delayed_branch(
        with_location(after_slot, target),
        link.then_some(after_slot),
        delay_slot(next, likely),
        fallthrough,
        taken,
    )
}

fn trap_flow(kind: Boundary) -> ControlFlow {
    ControlFlow {
        action: ControlAction::Boundary(ControlBoundary::Trap {
            kind,
            target: Some(ControlTarget::Indirect(
                IndirectTarget::GeneralExceptionVector,
            )),
            resume: None,
        }),
        fallthrough: None,
        delay_slot: None,
    }
}

fn instruction_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) -> Result<(), SemanticError> {
    use Instruction::*;
    match instruction {
        Nop => {}
        ThreeRegister {
            destination,
            left,
            right,
            ..
        } => {
            read_gprs(accesses, [*left, *right]);
            write_gpr(accesses, *destination, AccessOccurrence::Always);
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
        }
        | BitCount {
            destination,
            source,
            ..
        }
        | ByteTransform {
            destination,
            source,
            ..
        } => {
            read_gpr(accesses, *source);
            write_gpr(accesses, *destination, AccessOccurrence::Always);
        }
        LoadUpperImmediate { destination, .. } => {
            write_gpr(accesses, *destination, AccessOccurrence::Always)
        }
        ShiftVariable {
            destination,
            source,
            amount_register,
            ..
        } => {
            read_gprs(accesses, [*source, *amount_register]);
            write_gpr(accesses, *destination, AccessOccurrence::Always);
        }
        MultiplyDivide { left, right, .. } => {
            read_gprs(accesses, [*left, *right]);
            for register in [SpecialRegister::Hi, SpecialRegister::Lo] {
                write(
                    accesses,
                    Location::SpecialRegister(register),
                    AccessOccurrence::Always,
                );
            }
        }
        Accumulate {
            operation,
            left,
            right,
        } => {
            read_gprs(accesses, [*left, *right]);
            for register in [SpecialRegister::Hi, SpecialRegister::Lo] {
                if matches!(
                    operation,
                    AccumulateOperation::MultiplyAdd
                        | AccumulateOperation::MultiplyAddUnsigned
                        | AccumulateOperation::MultiplySubtract
                        | AccumulateOperation::MultiplySubtractUnsigned
                ) {
                    read(
                        accesses,
                        Location::SpecialRegister(register),
                        AccessOccurrence::Always,
                    );
                }
                write(
                    accesses,
                    Location::SpecialRegister(register),
                    AccessOccurrence::Always,
                );
            }
        }
        MoveFromSpecial {
            source,
            destination,
        } => {
            read(
                accesses,
                Location::SpecialRegister(*source),
                AccessOccurrence::Always,
            );
            write_gpr(accesses, *destination, AccessOccurrence::Always);
        }
        MoveToSpecial {
            destination,
            source,
        } => {
            read_gpr(accesses, *source);
            write(
                accesses,
                Location::SpecialRegister(*destination),
                AccessOccurrence::Always,
            );
        }
        ConditionalMove {
            destination,
            source,
            condition_register,
            condition,
        } => {
            read_gpr(accesses, *condition_register);
            if *condition_register != GeneralRegister::ZERO
                || *condition == crate::ConditionalMoveCondition::Zero
            {
                let occurrence = if *condition_register == GeneralRegister::ZERO {
                    AccessOccurrence::Always
                } else {
                    AccessOccurrence::Conditional
                };
                if source != condition_register && *source != GeneralRegister::ZERO {
                    read(accesses, Location::GeneralRegister(*source), occurrence);
                }
                write_gpr(accesses, *destination, occurrence);
            }
        }
        BitField {
            operation,
            destination,
            source,
            ..
        } => {
            read_gpr(accesses, *source);
            if *operation == BitFieldOperation::Insert {
                read_gpr(accesses, *destination);
            }
            write_gpr(accesses, *destination, AccessOccurrence::Always);
        }
        JumpRegister { source, link } => {
            read_gpr(accesses, *source);
            if let Some(link) = link {
                write_gpr(accesses, *link, AccessOccurrence::Always);
            }
        }
        Jump { link, target: _ } => {
            if *link {
                write_gpr(accesses, GeneralRegister::RA, AccessOccurrence::Always);
            }
        }
        EqualityBranch { left, right, .. } => {
            read_gprs(accesses, [*left, *right]);
        }
        SignBranch { source, link, .. } => {
            read_gpr(accesses, *source);
            if *link {
                write_gpr(accesses, GeneralRegister::RA, AccessOccurrence::Always);
            }
        }
        Memory {
            operation,
            register,
            base,
            offset,
        } => cpu_memory(*operation, *register, *base, *offset, accesses, references),
        Cache {
            operation,
            base,
            offset,
        } => {
            read_gpr(accesses, *base);
            write(
                accesses,
                Location::Implicit(ImplicitState::Cache(operation.code())),
                AccessOccurrence::Always,
            );
            add_address_reference(references, *base, *offset);
        }
        SystemCall { .. } => {
            exception_state(accesses);
            // SCCode (COP0 status register 21) supplies the dispatch
            // offset to the syscall handler. Software cannot write it.
            write(accesses, cp0(21), AccessOccurrence::Always);
        }
        Break { .. } => exception_state(accesses),
        Synchronize => write(
            accesses,
            Location::Implicit(ImplicitState::MemoryOrdering),
            AccessOccurrence::Always,
        ),
        ExceptionReturn => {
            // ALLEGREX p.42. ERL selects ErrorEPC or EPC. Either
            // path clears one status bit as well as LLbit.
            read(accesses, cp0(12), AccessOccurrence::Always);
            for selector in [14, 30] {
                read(accesses, cp0(selector), AccessOccurrence::Conditional);
            }
            write(accesses, cp0(12), AccessOccurrence::Always);
            write(
                accesses,
                Location::Implicit(ImplicitState::LoadLinkedReservation),
                AccessOccurrence::Always,
            );
        }
        SystemControlTransfer {
            to_control,
            general,
            control,
        } => {
            // YAPSPD §4.3.1. The TLB registers are absent. A '?' in
            // this map cannot justify a physical register access either.
            let writable = match control.index() {
                8 | 15 | 21 | 22 => false,
                9 | 11..=14 | 16 | 25 | 28..=30 => true,
                _ => return Err(SemanticError::UnspecifiedSystemControl { register: *control }),
            };
            if *to_control {
                read_gpr(accesses, *general);
                if writable {
                    write(
                        accesses,
                        Location::SystemControl(*control),
                        AccessOccurrence::Always,
                    );
                }
            } else {
                read(
                    accesses,
                    Location::SystemControl(*control),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, AccessOccurrence::Always);
            }
        }
        FloatingTransfer {
            to_floating,
            general,
            floating,
        } => {
            if *to_floating {
                read_gpr(accesses, *general);
                write(
                    accesses,
                    Location::FloatingRegister(*floating),
                    AccessOccurrence::Always,
                );
            } else {
                read(
                    accesses,
                    Location::FloatingRegister(*floating),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, AccessOccurrence::Always);
            }
        }
        FloatingControlTransfer {
            to_control,
            general,
            control,
        } => {
            if *to_control {
                read_gpr(accesses, *general);
                write(
                    accesses,
                    Location::FloatingControl(*control),
                    AccessOccurrence::Always,
                );
            } else {
                read(
                    accesses,
                    Location::FloatingControl(*control),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, AccessOccurrence::Always);
            }
        }
        FloatingBranch { .. } => {
            read(
                accesses,
                Location::FpuState(FpuState::Condition),
                AccessOccurrence::Always,
            );
        }
        FloatingMemory {
            store,
            floating,
            base,
            offset,
        } => scalar_floating_memory(*store, *floating, *base, *offset, accesses, references),
        FloatingBinary {
            destination,
            left,
            right,
            ..
        } => {
            for register in [*left, *right] {
                read(
                    accesses,
                    Location::FloatingRegister(register),
                    AccessOccurrence::Always,
                );
            }
            write(
                accesses,
                Location::FloatingRegister(*destination),
                AccessOccurrence::Always,
            );
            floating_arithmetic_state(accesses, true);
        }
        FloatingUnary {
            operation,
            destination,
            source,
        } => {
            read(
                accesses,
                Location::FloatingRegister(*source),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::FloatingRegister(*destination),
                AccessOccurrence::Always,
            );
            use crate::FloatingUnaryOperation::*;
            match operation {
                Move => {}
                AbsoluteValue | Negate => floating_arithmetic_state(accesses, false),
                SquareRoot => floating_arithmetic_state(accesses, true),
            }
        }
        ConvertWordToSingle {
            destination,
            source,
        } => {
            read(
                accesses,
                Location::FloatingRegister(*source),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::FloatingRegister(*destination),
                AccessOccurrence::Always,
            );
            floating_arithmetic_state(accesses, true);
        }
        ConvertSingleToWord {
            destination,
            source,
        }
        | FloatingRoundToWord {
            destination,
            source,
            ..
        } => {
            read(
                accesses,
                Location::FloatingRegister(*source),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::FloatingRegister(*destination),
                AccessOccurrence::Always,
            );
            floating_arithmetic_state(accesses, false);
        }
        FloatingCompare { left, right, .. } => {
            for register in [*left, *right] {
                read(
                    accesses,
                    Location::FloatingRegister(register),
                    AccessOccurrence::Always,
                );
            }
            write(
                accesses,
                Location::FpuState(FpuState::Condition),
                AccessOccurrence::Always,
            );
            floating_arithmetic_state(accesses, false);
        }
        Vfpu(vfpu) => vfpu_accesses(vfpu, at.prefixes, accesses, references),
    }
    Ok(())
}

fn cpu_memory(
    operation: MemoryOperation,
    register: GeneralRegister,
    base: GeneralRegister,
    offset: i16,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let (load, width, linked, conditional) = cpu_memory_kind(operation);
    read_gpr(accesses, base);
    let access = MemoryLocation {
        address: MemoryAddress { base, offset },
        width,
        selection: match operation {
            MemoryOperation::LoadWordLeft | MemoryOperation::StoreWordLeft => {
                ByteSelection::Through { element_bytes: 1 }
            }
            MemoryOperation::LoadWordRight | MemoryOperation::StoreWordRight => {
                ByteSelection::From { element_bytes: 1 }
            }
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
        write_gpr(accesses, register, AccessOccurrence::Always);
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
            write_gpr(accesses, register, AccessOccurrence::Always);
        }
    }
    if linked {
        write(
            accesses,
            Location::Implicit(ImplicitState::LoadLinkedReservation),
            AccessOccurrence::Always,
        );
    }
    if conditional {
        // SC samples LLbit for the store and the result (p.132).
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
        LoadWord => (true, MemoryWidth::Known(4), false, false),
        LoadWordLeft | LoadWordRight => (true, MemoryWidth::Merge(4), false, false),
        LoadLinked => (true, MemoryWidth::Known(4), true, false),
        StoreByte => (false, MemoryWidth::Known(1), false, false),
        StoreHalfword => (false, MemoryWidth::Known(2), false, false),
        StoreWord => (false, MemoryWidth::Known(4), false, false),
        StoreWordLeft | StoreWordRight => (false, MemoryWidth::Merge(4), false, false),
        StoreConditional => (false, MemoryWidth::Known(4), false, true),
    }
}

fn scalar_floating_memory(
    store: bool,
    floating: FloatingRegister,
    base: GeneralRegister,
    offset: i16,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    read_gpr(accesses, base);
    let access = MemoryLocation {
        address: MemoryAddress { base, offset },
        width: MemoryWidth::Known(4),
        selection: ByteSelection::Contiguous,
    };
    let memory = Location::Memory(access);
    if store {
        read(
            accesses,
            Location::FloatingRegister(floating),
            AccessOccurrence::Always,
        );
        write(accesses, memory, AccessOccurrence::Always);
    } else {
        read(accesses, memory, AccessOccurrence::Always);
        write(
            accesses,
            Location::FloatingRegister(floating),
            AccessOccurrence::Always,
        );
    }
    add_memory_reference(
        references,
        access,
        if store {
            ReferenceKind::Write
        } else {
            ReferenceKind::Read
        },
        AccessOccurrence::Always,
    );
}

// The VFPU suffix selects the operation width. A reduction writes a
// scalar, and packing or expanding changes the number of 32-bit lanes.
// Use the result view both for prefix masking and for register selection.
fn result_size(operation: VfpuOperation, size: VectorSize) -> VectorSize {
    use VectorSize::*;
    use VfpuOperation::*;
    match (operation, size) {
        (Average | Determinant | DotProduct | HomogeneousDotProduct | Sum, _) => Single,
        (IntegerToColor | IntegerToUnsignedColor, _) => Single,
        (FloatToHalf | IntegerToShort | IntegerToUnsignedShort, Pair) => Single,
        (FloatToHalf | IntegerToShort | IntegerToUnsignedShort, Quad) => Pair,
        (ConvertTo4444 | ConvertTo5551 | ConvertTo5650, _) => Pair,
        (ConvertColorToInteger | UnsignedColorToIntegerFloatScaled, _) => Quad,
        (HalfToFloat | ShortToInteger | UnsignedShortToInteger | OneComplementScaled, Single) => {
            Pair
        }
        (HalfToFloat | ShortToInteger | UnsignedShortToInteger | OneComplementScaled, Pair) => Quad,
        _ => size,
    }
}

fn vfpu_accesses(
    instruction: &VfpuInstruction,
    prefixes: VfpuPrefixState,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let operation = instruction.form().operation();
    let size = instruction.form().size().unwrap_or(VectorSize::Single);
    let rules = instruction.form().prefix_rules();
    let source_prefix = effective_source_prefix(prefixes.source, rules.source);
    let target_prefix = effective_source_prefix(prefixes.target, rules.target);
    let destination_prefix = effective_destination_prefix(prefixes.destination, rules.destination);
    match instruction.operands() {
        VfpuOperands::None => {
            if matches!(
                operation,
                VfpuOperation::Synchronize | VfpuOperation::SynchronizeCpu
            ) {
                write(
                    accesses,
                    Location::Implicit(ImplicitState::MemoryOrdering),
                    AccessOccurrence::Always,
                );
            }
        }
        VfpuOperands::Branch {
            condition,
            target: _,
        } => {
            read(
                accesses,
                vfpu_condition(*condition),
                AccessOccurrence::Always,
            );
        }
        VfpuOperands::MemoryVector {
            vector,
            base,
            offset,
        } => {
            let width = if matches!(
                operation,
                VfpuOperation::StoreLeft | VfpuOperation::StoreRight
            ) {
                MemoryWidth::Merge(vector_byte_len(size))
            } else {
                MemoryWidth::Known(vector_byte_len(size))
            };
            read_gpr(accesses, *base);
            let access = MemoryLocation {
                address: MemoryAddress {
                    base: *base,
                    offset: offset.value(),
                },
                width,
                selection: match operation {
                    VfpuOperation::StoreLeft => ByteSelection::Through { element_bytes: 4 },
                    VfpuOperation::StoreRight => ByteSelection::From { element_bytes: 4 },
                    _ => ByteSelection::Contiguous,
                },
            };
            let memory = Location::Memory(access);
            let store = matches!(
                operation,
                VfpuOperation::Store
                    | VfpuOperation::StoreWriteBuffer
                    | VfpuOperation::StoreLeft
                    | VfpuOperation::StoreRight
            );
            if store {
                if matches!(width, MemoryWidth::Merge(_)) {
                    read_store_lanes(accesses, *vector, access);
                } else {
                    read(
                        accesses,
                        vfpu_vector(*vector, size),
                        AccessOccurrence::Always,
                    );
                }
                write(accesses, memory, AccessOccurrence::Always);
            } else {
                read(accesses, memory, AccessOccurrence::Always);
                write(
                    accesses,
                    vfpu_vector(*vector, size),
                    AccessOccurrence::Always,
                );
            }
            add_memory_reference(
                references,
                access,
                if store {
                    ReferenceKind::Write
                } else {
                    ReferenceKind::Read
                },
                AccessOccurrence::Always,
            );
        }
        VfpuOperands::GeneralAndVector { general, vector } => {
            if operation == VfpuOperation::MoveFromVector {
                read(
                    accesses,
                    vfpu_vector(*vector, size),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general);
                write(
                    accesses,
                    vfpu_vector(*vector, size),
                    AccessOccurrence::Always,
                );
            }
        }
        VfpuOperands::GeneralAndControl { general, control } => {
            if operation == VfpuOperation::MoveFromControl {
                read(
                    accesses,
                    Location::VfpuControl(*control),
                    AccessOccurrence::Always,
                );
                write_gpr(accesses, *general, AccessOccurrence::Always);
            } else {
                read_gpr(accesses, *general);
                write(
                    accesses,
                    Location::VfpuControl(*control),
                    AccessOccurrence::Always,
                );
            }
        }
        VfpuOperands::ThreeVectors {
            destination,
            left,
            right,
        } => {
            if operation == VfpuOperation::HomogeneousDotProduct {
                read_homogeneous_vector(accesses, *left, size);
            } else {
                read_prefixed_vector(
                    accesses,
                    *left,
                    size,
                    source_prefix,
                    AccessOccurrence::Always,
                );
            }
            let right_size = if operation == VfpuOperation::Scale {
                VectorSize::Single
            } else {
                size
            };
            read_prefixed_vector(
                accesses,
                *right,
                right_size,
                target_prefix,
                AccessOccurrence::Always,
            );
            write_prefixed_vector(
                accesses,
                *destination,
                result_size(operation, size),
                destination_prefix,
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
        }
        VfpuOperands::TwoVectors {
            destination,
            source,
        }
        | VfpuOperands::ImmediateAndTwoVectors {
            destination,
            source,
            ..
        }
        | VfpuOperands::Immediate8AndTwoVectors {
            destination,
            source,
            ..
        } => {
            let source_size = if operation == VfpuOperation::Rotate {
                VectorSize::Single
            } else {
                size
            };
            read_prefixed_vector(
                accesses,
                *source,
                source_size,
                source_prefix,
                AccessOccurrence::Always,
            );
            write_prefixed_vector(
                accesses,
                *destination,
                result_size(operation, size),
                destination_prefix,
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
        }
        VfpuOperands::ConditionalMove {
            destination,
            source,
            condition,
        } => {
            if condition.index() == 6 {
                for bit in lane_conditions(size) {
                    read(accesses, vfpu_condition(bit), AccessOccurrence::Always);
                }
            } else {
                read(
                    accesses,
                    vfpu_condition(*condition),
                    AccessOccurrence::Always,
                );
            }
            read_prefixed_vector(
                accesses,
                *source,
                size,
                source_prefix,
                AccessOccurrence::Conditional,
            );
            write_prefixed_vector(
                accesses,
                *destination,
                size,
                destination_prefix,
                AccessOccurrence::Conditional,
            );
            prefix_state(accesses);
        }
        VfpuOperands::Compare {
            condition,
            left,
            right,
        } => {
            let (source, target) = comparison_sources(*condition);
            if source {
                read_prefixed_vector(
                    accesses,
                    *left,
                    size,
                    source_prefix,
                    AccessOccurrence::Always,
                );
            }
            if target {
                read_prefixed_vector(
                    accesses,
                    *right,
                    size,
                    target_prefix,
                    AccessOccurrence::Always,
                );
            }
            // VCMP preserves inactive lanes. Bits 4 and 5 are OR and AND.
            let summary = [4, 5].map(VfpuConditionBit::from_field);
            for bit in lane_conditions(size).chain(summary) {
                write(accesses, vfpu_condition(bit), AccessOccurrence::Always);
            }
            prefix_state(accesses);
        }
        VfpuOperands::Constant { destination, .. }
        | VfpuOperands::VectorImmediate16 { destination, .. }
        | VfpuOperands::DestinationVector { destination } => {
            write_prefixed_vector(
                accesses,
                *destination,
                size,
                destination_prefix,
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
            if matches!(
                operation,
                VfpuOperation::RandomFloat1
                    | VfpuOperation::RandomFloat2
                    | VfpuOperation::RandomInteger
            ) {
                random_state(accesses, true);
            }
        }
        VfpuOperands::ControlAndVector { control, vector } => {
            if operation == VfpuOperation::MoveFromVfpuControl {
                read(
                    accesses,
                    Location::VfpuControl(*control),
                    AccessOccurrence::Always,
                );
                write(
                    accesses,
                    vfpu_vector(*vector, VectorSize::Single),
                    AccessOccurrence::Always,
                );
            } else {
                read(
                    accesses,
                    vfpu_vector(*vector, VectorSize::Single),
                    AccessOccurrence::Always,
                );
                write(
                    accesses,
                    Location::VfpuControl(*control),
                    AccessOccurrence::Always,
                );
            }
        }
        VfpuOperands::SourcePrefix { .. } => write(
            accesses,
            Location::VfpuControl(if operation == VfpuOperation::SourcePrefix {
                VfpuControlRegister::SourcePrefix
            } else {
                VfpuControlRegister::TargetPrefix
            }),
            AccessOccurrence::Always,
        ),
        VfpuOperands::DestinationPrefix { .. } => write(
            accesses,
            Location::VfpuControl(VfpuControlRegister::DestinationPrefix),
            AccessOccurrence::Always,
        ),
        VfpuOperands::SourceVector { source } => {
            read(
                accesses,
                vfpu_vector(*source, size),
                AccessOccurrence::Always,
            );
            if operation == VfpuOperation::RandomSeed {
                random_state(accesses, false);
            }
        }
        VfpuOperands::ThreeMatrices {
            destination,
            left,
            right,
        } => {
            // Report the encoded orientation of the same physical submatrix.
            let vs = left.vmmul_transpose(size).expect("VMMUL has a matrix size");
            read(accesses, vfpu_matrix(vs, size), AccessOccurrence::Always);
            read(
                accesses,
                vfpu_matrix(*right, size),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                vfpu_matrix(*destination, size),
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
        }
        VfpuOperands::TwoMatrices {
            destination,
            source,
        } => {
            read(
                accesses,
                vfpu_matrix(*source, size),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                vfpu_matrix(*destination, size),
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
        }
        VfpuOperands::DestinationMatrix { destination } => {
            write(
                accesses,
                vfpu_matrix(*destination, size),
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
        }
        VfpuOperands::MatrixScale {
            destination,
            source,
            scale,
        } => {
            read(
                accesses,
                vfpu_matrix(*source, size),
                AccessOccurrence::Always,
            );
            read(
                accesses,
                vfpu_vector(*scale, VectorSize::Single),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                vfpu_matrix(*destination, size),
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
        }
        VfpuOperands::MatrixVectorTransform {
            destination,
            matrix,
            vector,
        } => {
            read(
                accesses,
                vfpu_matrix(*matrix, size),
                AccessOccurrence::Always,
            );
            if matches!(
                operation,
                VfpuOperation::HomogeneousTransform2
                    | VfpuOperation::HomogeneousTransform3
                    | VfpuOperation::HomogeneousTransform4
            ) {
                read_homogeneous_vector(accesses, *vector, size);
            } else {
                read(
                    accesses,
                    vfpu_vector(*vector, size),
                    AccessOccurrence::Always,
                );
            }
            write(
                accesses,
                vfpu_vector(*destination, size),
                AccessOccurrence::Always,
            );
            prefix_state(accesses);
        }
    }
}

// SVL.Q takes the most significant words, SVR.Q the least significant.
// With an unknown base the first such word is the only guaranteed input.
fn read_store_lanes(
    accesses: &mut Vec<LocationAccess<Location>>,
    vector: VectorRegister,
    access: MemoryLocation,
) {
    let size = VectorSize::Quad;
    let left = matches!(access.selection, ByteSelection::Through { .. });
    let count = (access.address.base == GeneralRegister::ZERO).then(|| {
        access
            .bytes()
            .offsets(0)
            .expect("quadword of 32-bit elements")
            .len()
            / 4
    });
    for (i, &component) in active_components(size).iter().enumerate() {
        let rank = if left { 3 - i } else { i };
        if count.is_some_and(|n| rank >= n) {
            continue;
        }
        let occurrence = if rank == 0 || count.is_some() {
            AccessOccurrence::Always
        } else {
            AccessOccurrence::Conditional
        };
        read(
            accesses,
            vfpu_vector_lane(vector, size, component),
            occurrence,
        );
    }
}

fn vfpu_vector(register: VectorRegister, size: VectorSize) -> Location {
    Location::VfpuVector { register, size }
}

fn vfpu_vector_lane(
    register: VectorRegister,
    size: VectorSize,
    component: VectorComponent,
) -> Location {
    Location::VfpuVectorLane {
        register,
        size,
        component,
    }
}

fn active_components(size: VectorSize) -> &'static [VectorComponent] {
    const COMPONENTS: [VectorComponent; 4] = [
        VectorComponent::X,
        VectorComponent::Y,
        VectorComponent::Z,
        VectorComponent::W,
    ];
    &COMPONENTS[..match size {
        VectorSize::Single => 1,
        VectorSize::Pair => 2,
        VectorSize::Triple => 3,
        VectorSize::Quad => 4,
    }]
}

fn effective_source_prefix(state: SourcePrefixState, rule: VfpuPrefixUse) -> SourcePrefixState {
    if matches!(rule, VfpuPrefixUse::Valid | VfpuPrefixUse::OnlySwizzle) {
        state
    } else {
        SourcePrefixState::Inactive
    }
}

fn effective_destination_prefix(
    state: DestinationPrefixState,
    rule: VfpuPrefixUse,
) -> DestinationPrefixState {
    if matches!(rule, VfpuPrefixUse::Valid | VfpuPrefixUse::OnlyWriteMask) {
        state
    } else {
        DestinationPrefixState::Inactive
    }
}

// The final factor is 1.0. Retain the encoded register view when
// dropping that lane: the starting row can depend on the full size.
fn read_homogeneous_vector(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorRegister,
    size: VectorSize,
) {
    let (_, components) = active_components(size)
        .split_last()
        .expect("nonempty vector");
    for &component in components {
        read(
            accesses,
            vfpu_vector_lane(register, size, component),
            AccessOccurrence::Always,
        );
    }
}

fn read_prefixed_vector(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorRegister,
    size: VectorSize,
    prefix: SourcePrefixState,
    occurrence: AccessOccurrence,
) {
    match prefix {
        SourcePrefixState::Inactive => {
            for component in active_components(size) {
                read(
                    accesses,
                    vfpu_vector_lane(register, size, *component),
                    occurrence,
                );
            }
        }
        SourcePrefixState::Known(lanes) => {
            for lane in lanes.iter().take(active_components(size).len()) {
                if let SourcePrefixValue::Component { component, .. } = lane.value {
                    read(
                        accesses,
                        vfpu_vector_lane(register, size, component),
                        occurrence,
                    );
                }
            }
        }
        SourcePrefixState::Unknown => {
            for component in active_components(size) {
                read(
                    accesses,
                    vfpu_vector_lane(register, size, *component),
                    AccessOccurrence::Conditional,
                );
            }
        }
    }
}

fn write_prefixed_vector(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: VectorRegister,
    size: VectorSize,
    prefix: DestinationPrefixState,
    occurrence: AccessOccurrence,
) {
    match prefix {
        DestinationPrefixState::Inactive => {
            for component in active_components(size) {
                write(
                    accesses,
                    vfpu_vector_lane(register, size, *component),
                    occurrence,
                );
            }
        }
        DestinationPrefixState::Known(lanes) => {
            for (component, lane) in active_components(size).iter().zip(lanes) {
                if !lane.mask {
                    write(
                        accesses,
                        vfpu_vector_lane(register, size, *component),
                        occurrence,
                    );
                }
            }
        }
        DestinationPrefixState::Unknown => {
            for component in active_components(size) {
                write(
                    accesses,
                    vfpu_vector_lane(register, size, *component),
                    AccessOccurrence::Conditional,
                );
            }
        }
    }
}

fn vfpu_matrix(register: MatrixRegister, size: VectorSize) -> Location {
    Location::VfpuMatrix { register, size }
}

fn vfpu_condition(condition: VfpuConditionBit) -> Location {
    Location::VfpuCondition(condition)
}

fn lane_conditions(size: VectorSize) -> impl Iterator<Item = VfpuConditionBit> {
    active_components(size)
        .iter()
        .map(|&component| VfpuConditionBit::from_field(component as u8))
}

fn prefix_state(accesses: &mut Vec<LocationAccess<Location>>) {
    for control in [
        VfpuControlRegister::SourcePrefix,
        VfpuControlRegister::TargetPrefix,
        VfpuControlRegister::DestinationPrefix,
    ] {
        read(
            accesses,
            Location::VfpuControl(control),
            AccessOccurrence::Always,
        );
        write(
            accesses,
            Location::VfpuControl(control),
            AccessOccurrence::Always,
        );
    }
}

fn random_state(accesses: &mut Vec<LocationAccess<Location>>, produces_value: bool) {
    for control in [
        VfpuControlRegister::RandomState0,
        VfpuControlRegister::RandomState1,
        VfpuControlRegister::RandomState2,
        VfpuControlRegister::RandomState3,
        VfpuControlRegister::RandomState4,
        VfpuControlRegister::RandomState5,
        VfpuControlRegister::RandomState6,
        VfpuControlRegister::RandomState7,
    ] {
        if produces_value {
            read(
                accesses,
                Location::VfpuControl(control),
                AccessOccurrence::Always,
            );
        }
        write(
            accesses,
            Location::VfpuControl(control),
            AccessOccurrence::Always,
        );
    }
}

fn vector_byte_len(size: VectorSize) -> u8 {
    match size {
        VectorSize::Single => 4,
        VectorSize::Pair => 8,
        VectorSize::Triple => 12,
        VectorSize::Quad => 16,
    }
}

fn cp0(selector: u8) -> Location {
    Location::SystemControl(SystemControlRegister::new(selector).unwrap())
}

fn exception_state(accesses: &mut Vec<LocationAccess<Location>>) {
    read(accesses, cp0(12), AccessOccurrence::Always);
    for selector in [12, 13, 14] {
        write(accesses, cp0(selector), AccessOccurrence::Always);
    }
}

fn floating_arithmetic_state(accesses: &mut Vec<LocationAccess<Location>>, reads_rounding: bool) {
    if reads_rounding {
        read(
            accesses,
            Location::FpuState(FpuState::RoundingMode),
            AccessOccurrence::Always,
        );
    }
    // The fields that select exception handling and those updated by
    // it share one location. A possible fault is not a full overwrite.
    let state = Location::FpuState(FpuState::ExceptionState);
    read(accesses, state, AccessOccurrence::Conditional);
    write(accesses, state, AccessOccurrence::Conditional);
}

fn read_gprs<const N: usize>(
    accesses: &mut Vec<LocationAccess<Location>>,
    registers: [GeneralRegister; N],
) {
    for register in registers {
        read_gpr(accesses, register);
    }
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

fn write_gpr(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: GeneralRegister,
    occurrence: AccessOccurrence,
) {
    if register != GeneralRegister::ZERO {
        write(accesses, Location::GeneralRegister(register), occurrence);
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
    use StorageRelation::*;
    // Public callers may construct a location from a raw selector.
    // Only six of its eight encodings name physical storage.
    if [left, right]
        .iter()
        .any(|p| matches!(p, Location::VfpuCondition(k) if !k.is_condition_bit()))
    {
        return Unknown;
    }
    if left == right {
        return Same;
    }
    match (left, right) {
        (
            Location::FloatingControl(FloatingControlRegister::ControlStatus),
            Location::FpuState(_),
        )
        | (
            Location::FpuState(_),
            Location::FloatingControl(FloatingControlRegister::ControlStatus),
        ) => Overlapping,
        (Location::VfpuControl(VfpuControlRegister::Condition), Location::VfpuCondition(_))
        | (Location::VfpuCondition(_), Location::VfpuControl(VfpuControlRegister::Condition)) => {
            Overlapping
        }
        (
            Location::VfpuVector { .. }
            | Location::VfpuVectorLane { .. }
            | Location::VfpuMatrix { .. },
            Location::VfpuVector { .. }
            | Location::VfpuVectorLane { .. }
            | Location::VfpuMatrix { .. },
        ) => vfpu_storage::relation(left, right),
        (Location::Memory(left), Location::Memory(right)) => left.relation(*right),
        _ => Disjoint,
    }
}

impl typed_isa_core::StaticSemantics for Allegrex {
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
        instruction: &Instruction,
        _at: &AnalysisPoint,
        facts: &mut InstructionSemantics,
    ) -> Result<(), SemanticError> {
        slot::validate(transfer, instruction, &facts.location_accesses)
    }

    fn after_delay_slot(destination: AnalysisPoint, after: &AnalysisPoint) -> AnalysisPoint {
        with_location(*after, destination.location)
    }

    fn storage_relation(left: &Self::Location, right: &Self::Location) -> StorageRelation {
        storage_relation(left, right)
    }
}
