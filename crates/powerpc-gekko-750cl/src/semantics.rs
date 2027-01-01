//! Complete static meaning shared by the Gekko and PowerPC 750CL profiles.

mod fpscr;
mod memory;
mod storage;
pub(crate) use storage::storage_relation;

use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, ControlTarget, LocationAccess,
    ReferenceKind, StaticReference, StorageRelation,
};

use crate::{
    ConditionRegisterBit, ConditionRegisterField, EncodeError, FloatingRegister, GeneralRegister,
    Instruction, InstructionForm, Operand, PairedSingleWidth, QuantizationRegister,
    SegmentRegister, SpecialPurposeRegister, TimeBaseRegister,
};

/// Placed PowerPC instruction used by static analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnalysisPoint {
    /// 32-bit architectural instruction address.
    pub location: crate::CodeLocation,
}

impl AnalysisPoint {
    /// Constructs a placed instruction.
    pub const fn new(location: crate::CodeLocation) -> Self {
        Self { location }
    }
}

/// Runtime-derived PowerPC control destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndirectTarget {
    /// Target read from the link register.
    LinkRegister,
    /// Target read from the count register.
    CountRegister,
    /// Target and machine state restored by `rfi`.
    ReturnFromInterrupt,
    /// System-call vector selected by machine configuration.
    SystemCallVector,
    /// Program exception vector selected by a trap instruction.
    ProgramExceptionVector,
}

/// Synchronous PowerPC boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// `sc` system-call exception.
    SystemCall,
    /// Conditional `tw` or `twi` program exception.
    Trap,
}

/// Effective-address rule used by a memory instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryAddress {
    /// Base register plus a signed displacement.
    BaseOffset {
        /// `None` represents the architectural zero base selected by r0.
        base: Option<GeneralRegister>,
        /// Signed byte displacement.
        offset: i16,
    },
    /// Base register plus index register.
    BaseIndex {
        /// `None` represents the architectural zero base selected by r0.
        base: Option<GeneralRegister>,
        /// Index register.
        index: GeneralRegister,
    },
    /// A modified line displaced by allocating the block selected by
    /// (base|0) + index. Its old tag, hence its address, is unknown.
    EvictedCacheBlock {
        /// Base of the requesting address, or the architectural zero.
        base: Option<GeneralRegister>,
        /// Index of the requesting address.
        index: GeneralRegister,
    },
}

/// Independent GQR fields that select the representation of a memory element.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QuantizationSource {
    /// LD_TYPE of the selected graphics quantization register.
    Load(QuantizationRegister),
    /// ST_TYPE of the selected graphics quantization register.
    Store(QuantizationRegister),
}

/// Width of a PowerPC memory operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryWidth {
    /// Fixed contiguous byte count.
    Known(u8),
    /// String or multiple-register transfer with a known byte count.
    Sequence(u8),
    /// String transfer whose count is read from XER.
    XerSelectedSequence,
    /// Quantized paired-single transfer whose element representation is GQR-defined.
    Quantized {
        /// One element or a pair of elements.
        width: PairedSingleWidth,
        /// Register and direction supplying the memory type.
        source: QuantizationSource,
    },
    /// Naturally aligned 32-byte cache block on these two processors.
    CacheBlock,
}

/// Symbolic PowerPC memory storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemoryLocation {
    /// Effective-address rule.
    pub address: MemoryAddress,
    /// Transfer width.
    pub width: MemoryWidth,
}

/// Stable implicit processor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImplicitState {
    /// Machine state register.
    MachineState,
    /// Reservation used by `lwarx` and `stwcx.`.
    Reservation,
    /// Translation lookaside buffer state.
    Tlb,
    /// The segment-register bank selected indirectly from a general register.
    SegmentRegisters,
    /// Cache state selected by a cache instruction.
    Cache,
    /// Ordering state established by synchronization instructions.
    MemoryOrdering,
}

/// Independently addressable fields of the fixed-point exception register.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IntegerExceptionField {
    /// Sticky summary-overflow bit (`XER[SO]`).
    SummaryOverflow,
    /// Overflow bit (`XER[OV]`).
    Overflow,
    /// Carry bit (`XER[CA]`).
    Carry,
    /// Runtime byte count used by indexed string transfers.
    StringByteCount,
}

/// A logical component of an FPR used by a paired-single instruction.
/// The physical layout relative to a double is unspecified.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PairedSingleLane {
    /// Component selected by the 0 forms.
    Ps0,
    /// Component selected by the 1 forms.
    Ps1,
}

/// PowerPC architectural storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// One 32-bit general-purpose register.
    GeneralRegister(GeneralRegister),
    /// A wrapping sequence of general-purpose registers used by string/multiple forms.
    GeneralRegisterRange {
        /// First register.
        first: GeneralRegister,
        /// Number of register bytes, including any cleared bytes after an LSWI.
        byte_len: u8,
    },
    /// A wrapping general-register sequence whose byte count comes from XER.
    GeneralRegisterRangeSelectedByXer {
        /// First register in the sequence.
        first: GeneralRegister,
    },
    /// One 64-bit floating-point or paired-single register.
    FloatingRegister(FloatingRegister),
    /// One selected component of a paired-single register.
    PairedSingle(FloatingRegister, PairedSingleLane),
    /// Whole 32-bit condition register.
    ConditionRegister,
    /// One four-bit condition-register field.
    ConditionField(ConditionRegisterField),
    /// One condition-register bit.
    ConditionBit(ConditionRegisterBit),
    /// Whole floating-point status/control register.
    FloatingStatusControl,
    /// One FPSCR field selected by a mask or field index.
    FloatingStatusField(u8),
    /// One FPSCR bit, numbered from the most significant bit (FX = 0).
    FloatingStatusBit(crate::BitIndex),
    /// One segment register.
    SegmentRegister(SegmentRegister),
    /// One special-purpose register.
    SpecialPurposeRegister(SpecialPurposeRegister),
    /// One independently observable field of XER.
    IntegerExceptionField(IntegerExceptionField),
    /// One time-base half.
    TimeBase(TimeBaseRegister),
    /// One graphics quantization register.
    QuantizationRegister(QuantizationRegister),
    /// The LD or ST type and scale fields in one GQR.
    QuantizationFields(QuantizationSource),
    /// Stable implicit state.
    Implicit(ImplicitState),
    /// Symbolic memory storage.
    Memory(MemoryLocation),
}

/// Statically resolved PowerPC address reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Data range addressed with the architectural zero base.
    Memory {
        /// First referenced byte.
        address: u32,
        /// Referenced byte count when fixed.
        byte_len: u8,
    },
    /// Address formed without claiming a data transfer.
    Address(u32),
}

/// Failure to form sound profile-specific static facts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SemanticError {
    /// The instruction is not encodable by the Gekko exact profile.
    #[error("Gekko semantic validation failed: {0}")]
    Gekko(EncodeError),
    /// The instruction is not encodable by the PowerPC 750CL exact profile.
    #[error("PowerPC 750CL semantic validation failed: {0}")]
    PowerPc750Cl(EncodeError),
}

/// Shared control-flow result specialized with PowerPC vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<AnalysisPoint, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with PowerPC vocabulary.
pub type InstructionSemantics = typed_isa_core::InstructionSemantics<
    AnalysisPoint,
    IndirectTarget,
    Boundary,
    Location,
    Reference,
>;

#[derive(Debug, Clone, Copy)]
pub(crate) enum Profile {
    Gekko,
    PowerPc750Cl,
}

pub(crate) fn semantics(
    instruction: &Instruction,
    at: AnalysisPoint,
    profile: Profile,
) -> Result<InstructionSemantics, SemanticError> {
    match profile {
        Profile::Gekko => {
            crate::encode_gekko_word(instruction, at.location).map_err(SemanticError::Gekko)?
        }
        Profile::PowerPc750Cl => crate::encode_750cl_word(instruction, at.location)
            .map_err(SemanticError::PowerPc750Cl)?,
    };
    let next = AnalysisPoint::new(at.location.wrapping_add(4));
    let mut accesses = Vec::new();
    let mut references = Vec::new();
    derive_accesses(instruction, &mut accesses, &mut references);
    let control_flow = control_flow(instruction, next);
    if let Some(occurrence) = control_flow.trap_occurrence() {
        exception_entry(&mut accesses, occurrence);
    }
    Ok(InstructionSemantics {
        control_flow,
        location_accesses: accesses,
        static_references: references,
    })
}

fn control_flow(instruction: &Instruction, next: AnalysisPoint) -> ControlFlow {
    let form = instruction.form();
    let modifiers = instruction.modifiers();
    match form {
        InstructionForm::B => {
            let target = branch_target(instruction);
            branch_action(target, modifiers.link, next, None)
        }
        InstructionForm::Bc => {
            let target = branch_target(instruction);
            branch_action(
                target,
                modifiers.link,
                next,
                branch_fallthrough(instruction, next),
            )
        }
        InstructionForm::Bclr => ControlFlow {
            action: if modifiers.link {
                ControlAction::LinkedTransfer {
                    target: ControlTarget::Indirect(IndirectTarget::LinkRegister),
                    return_site: next,
                }
            } else {
                ControlAction::Transfer {
                    target: ControlTarget::Indirect(IndirectTarget::LinkRegister),
                }
            },
            fallthrough: branch_fallthrough(instruction, next),
            delay_slot: None,
        },
        InstructionForm::Bcctr => ControlFlow {
            action: if modifiers.link {
                ControlAction::LinkedTransfer {
                    target: ControlTarget::Indirect(IndirectTarget::CountRegister),
                    return_site: next,
                }
            } else {
                ControlAction::Transfer {
                    target: ControlTarget::Indirect(IndirectTarget::CountRegister),
                }
            },
            fallthrough: branch_fallthrough(instruction, next),
            delay_slot: None,
        },
        InstructionForm::Sc => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Trap {
                kind: Boundary::SystemCall,
                target: Some(ControlTarget::Indirect(IndirectTarget::SystemCallVector)),
                resume: None,
            }),
            fallthrough: None,
            delay_slot: None,
        },
        InstructionForm::Tw | InstructionForm::Twi => {
            let taken = trap_predicate(instruction);
            ControlFlow {
                action: if taken == Some(false) {
                    ControlAction::Continue
                } else {
                    ControlAction::Boundary(ControlBoundary::Trap {
                        kind: Boundary::Trap,
                        target: Some(ControlTarget::Indirect(
                            IndirectTarget::ProgramExceptionVector,
                        )),
                        resume: None,
                    })
                },
                fallthrough: (taken != Some(true)).then_some(next),
                delay_slot: None,
            }
        }
        InstructionForm::Rfi => ControlFlow {
            action: ControlAction::ExceptionReturn {
                target: IndirectTarget::ReturnFromInterrupt,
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

// TO selects a union of signed LT/GT, EQ and unsigned LT/GT. The
// signed and unsigned orderings disagree exactly when the signs differ.
// All five outcomes are possible for independent GPRs. A sign-extended
// immediate can only reach the endpoints 0 and -1 of its own sign group.
fn trap_predicate(instruction: &Instruction) -> Option<bool> {
    let [
        Operand::TrapCondition(to),
        Operand::GeneralRegister(left),
        right,
    ] = instruction.operands()
    else {
        unreachable!("validated trap operands")
    };
    let (both_less, both_greater, negative_left, negative_right) = match right {
        Operand::GeneralRegister(r) => {
            let distinct = left != r;
            (distinct, distinct, distinct, distinct)
        }
        Operand::SignedImmediate(value) => (*value != 0, *value != -1, *value >= 0, *value < 0),
        _ => unreachable!("validated right operand"),
    };
    let hits = |bits| to.value() & bits != 0;
    let equal = hits(0b00100);
    for (possible, bits) in [
        (both_less, 0b10010),
        (both_greater, 0b01001),
        (negative_left, 0b10001),
        (negative_right, 0b01010),
    ] {
        if possible && hits(bits) != equal {
            return None;
        }
    }
    Some(equal)
}

fn branch_action(
    target: u32,
    link: bool,
    next: AnalysisPoint,
    fallthrough: Option<AnalysisPoint>,
) -> ControlFlow {
    ControlFlow {
        action: if link {
            ControlAction::LinkedTransfer {
                target: ControlTarget::Direct(AnalysisPoint::new(target)),
                return_site: next,
            }
        } else {
            ControlAction::Transfer {
                target: ControlTarget::Direct(AnalysisPoint::new(target)),
            }
        },
        fallthrough,
        delay_slot: None,
    }
}

fn branch_target(instruction: &Instruction) -> u32 {
    instruction
        .operands()
        .iter()
        .find_map(|operand| match operand {
            Operand::BranchTarget(target) => Some(*target),
            _ => None,
        })
        .expect("branch form has a validated branch target")
}

fn branch_fallthrough(instruction: &Instruction, next: AnalysisPoint) -> Option<AnalysisPoint> {
    conditional_branch(instruction).then_some(next)
}

fn conditional_branch(instruction: &Instruction) -> bool {
    let options = instruction
        .operands()
        .iter()
        .find_map(|operand| match operand {
            Operand::BranchOptions(options) => Some(*options),
            _ => None,
        });
    options.is_none_or(|options| options.value() & 0b1_0100 != 0b1_0100)
}

fn derive_accesses(
    instruction: &Instruction,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    if let Some(transfer) = memory::transfer(instruction) {
        memory::accesses(instruction, transfer, accesses, references);
    } else {
        non_memory_operand_accesses(instruction, accesses);
    }
    control_and_system_accesses(instruction, accesses);
    modifier_accesses(instruction, accesses);
}

fn non_memory_operand_accesses(
    instruction: &Instruction,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let form = instruction.form();
    match form {
        InstructionForm::B
        | InstructionForm::Bc
        | InstructionForm::Bcctr
        | InstructionForm::Bclr
        | InstructionForm::Sc
        | InstructionForm::Rfi
        | InstructionForm::Isync
        | InstructionForm::Sync
        | InstructionForm::Eieio
        | InstructionForm::Tlbsync => {}
        InstructionForm::Tw | InstructionForm::Twi | InstructionForm::Tlbie => {
            for operand in instruction.operands() {
                read_operand(accesses, *operand);
            }
        }
        InstructionForm::Addi | InstructionForm::Addis => {
            write_operand(accesses, instruction.operands()[0]);
            if let Operand::GeneralRegister(base) = instruction.operands()[1]
                && base.value() != 0
            {
                read(
                    accesses,
                    Location::GeneralRegister(base),
                    AccessOccurrence::Always,
                );
            }
        }
        InstructionForm::Mfspr => {
            write_operand(accesses, instruction.operands()[0]);
            read_operand(accesses, instruction.operands()[1]);
        }
        InstructionForm::Mtspr => {
            // Gekko p. 2-7 and 750CL §2.1.1 accept these two writes
            // during boot without implementing the destination registers.
            let destination = instruction.operands()[0];
            if !matches!(
                destination,
                Operand::SpecialPurposeRegister(
                    SpecialPurposeRegister::UserSampledDataAddress
                        | SpecialPurposeRegister::SampledDataAddress
                )
            ) {
                write_operand(accesses, destination);
            }
            read_operand(accesses, instruction.operands()[1]);
        }
        InstructionForm::Mfcr
        | InstructionForm::Mfmsr
        | InstructionForm::Mfsr
        | InstructionForm::Mftb => {
            write_operand(accesses, instruction.operands()[0]);
            for operand in &instruction.operands()[1..] {
                read_operand(accesses, *operand);
            }
            match form {
                InstructionForm::Mfcr => read(
                    accesses,
                    Location::ConditionRegister,
                    AccessOccurrence::Always,
                ),
                InstructionForm::Mfmsr => read(
                    accesses,
                    Location::Implicit(ImplicitState::MachineState),
                    AccessOccurrence::Always,
                ),
                _ => {}
            }
        }
        InstructionForm::Mfsrin => {
            write_operand(accesses, instruction.operands()[0]);
            read_operand(accesses, instruction.operands()[1]);
            read(
                accesses,
                Location::Implicit(ImplicitState::SegmentRegisters),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Mtcrf => {
            read_operand(accesses, instruction.operands()[1]);
            let Operand::ConditionRegisterMask(mask) = instruction.operands()[0] else {
                unreachable!("validated mtcrf has a condition-register mask")
            };
            for field in 0..8 {
                if mask.bits() & (0x80 >> field) != 0 {
                    write(
                        accesses,
                        Location::ConditionField(ConditionRegisterField::new(field).unwrap()),
                        AccessOccurrence::Always,
                    );
                }
            }
        }
        InstructionForm::Mtmsr => {
            read_operand(accesses, instruction.operands()[0]);
            write(
                accesses,
                Location::Implicit(ImplicitState::MachineState),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Mtsr => {
            let Operand::SegmentRegister(register) = instruction.operands()[0] else {
                unreachable!("validated mtsr has a segment-register destination")
            };
            read_operand(accesses, instruction.operands()[1]);
            write(
                accesses,
                Location::SegmentRegister(register),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Mtsrin => {
            for operand in instruction.operands() {
                read_operand(accesses, *operand);
            }
            write(
                accesses,
                Location::Implicit(ImplicitState::SegmentRegisters),
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Mffs => {
            write_operand(accesses, instruction.operands()[0]);
            read(
                accesses,
                Location::FloatingStatusControl,
                AccessOccurrence::Always,
            );
        }
        InstructionForm::Mtfsf
        | InstructionForm::Mtfsfi
        | InstructionForm::Mtfsb0
        | InstructionForm::Mtfsb1
        | InstructionForm::Mcrfs => fpscr::accesses(instruction, accesses),
        InstructionForm::Mcrxr => {
            write_operand(accesses, instruction.operands()[0]);
            for field in [
                IntegerExceptionField::SummaryOverflow,
                IntegerExceptionField::Overflow,
                IntegerExceptionField::Carry,
            ] {
                read_write(accesses, Location::IntegerExceptionField(field));
            }
        }
        _ if is_compare_form(form) => {
            write_operand(accesses, instruction.operands()[0]);
            for index in 1..instruction.operands().len() {
                read_input(accesses, instruction, index);
            }
            if is_floating_compare_form(form) {
                read_write(accesses, Location::FloatingStatusControl);
            } else if matches!(
                form,
                InstructionForm::Cmp
                    | InstructionForm::Cmpl
                    | InstructionForm::Cmpi
                    | InstructionForm::Cmpli
            ) {
                read(
                    accesses,
                    Location::IntegerExceptionField(IntegerExceptionField::SummaryOverflow),
                    AccessOccurrence::Always,
                );
            }
        }
        InstructionForm::Fsel | InstructionForm::PsSel => select_accesses(instruction, accesses),
        InstructionForm::Rlwimi => {
            let [.., Operand::ShiftOrMaskBit(mb), Operand::ShiftOrMaskBit(me)] =
                instruction.operands()
            else {
                unreachable!("validated rotate mask")
            };
            // An inclusive wraparound mask can also replace all 32 bits.
            if (me.value() + 1) % 32 != mb.value() {
                read_operand(accesses, instruction.operands()[0]);
            }
            write_operand(accesses, instruction.operands()[0]);
            for operand in &instruction.operands()[1..] {
                read_operand(accesses, *operand);
            }
        }
        _ => {
            let mut wrote_destination = false;
            for (index, operand) in instruction.operands().iter().enumerate() {
                if !wrote_destination && operand_can_be_destination(*operand) {
                    write_operand(accesses, *operand);
                    wrote_destination = true;
                } else {
                    read_input(accesses, instruction, index);
                }
            }
        }
    }
    if updates_floating_status(form) {
        read_write(accesses, Location::FloatingStatusControl);
    }
}

// MPCFPE fsel and Gekko ps_sel. Only the chosen source supplies a
// value. With paired singles, the choices are independent per lane.
fn select_accesses(instruction: &Instruction, accesses: &mut Vec<LocationAccess<Location>>) {
    use Operand::FloatingRegister as F;
    let &[F(d), F(a), F(c), F(b)] = instruction.operands() else {
        unreachable!("validated floating select")
    };
    write(
        accesses,
        Location::FloatingRegister(d),
        AccessOccurrence::Always,
    );
    read(
        accesses,
        Location::FloatingRegister(a),
        AccessOccurrence::Always,
    );
    if b == c {
        read(
            accesses,
            Location::FloatingRegister(b),
            AccessOccurrence::Always,
        );
        return;
    }
    for r in [b, c] {
        if r == a {
            continue;
        }
        if instruction.form() == InstructionForm::PsSel {
            for lane in [PairedSingleLane::Ps0, PairedSingleLane::Ps1] {
                read(
                    accesses,
                    Location::PairedSingle(r, lane),
                    AccessOccurrence::Conditional,
                );
            }
        } else {
            read(
                accesses,
                Location::FloatingRegister(r),
                AccessOccurrence::Conditional,
            );
        }
    }
}

// IBM 750CL paired-single equations. Indices use typed operand order
// D,A,C,B for A-form sums and multiply-adds. Both sums add A0 to B1.
fn read_input(
    accesses: &mut Vec<LocationAccess<Location>>,
    instruction: &Instruction,
    index: usize,
) {
    use InstructionForm::*;
    use PairedSingleLane::*;
    let operand = instruction.operands()[index];
    let lane = match (instruction.form(), index) {
        (PsCmpo0 | PsCmpu0 | PsMerge00, _) | (PsMerge01, 1) | (PsMerge10, 2) => Ps0,
        (PsCmpo1 | PsCmpu1 | PsMerge11, _) | (PsMerge10, 1) | (PsMerge01, 2) => Ps1,
        (PsSum0 | PsSum1, 1) | (PsSum1 | PsMuls0 | PsMadds0, 2) => Ps0,
        (PsSum0 | PsSum1, 3) | (PsSum0 | PsMuls1 | PsMadds1, 2) => Ps1,
        _ => return read_operand(accesses, operand),
    };
    let Operand::FloatingRegister(reg) = operand else {
        unreachable!("validated paired-single source")
    };
    read(
        accesses,
        Location::PairedSingle(reg, lane),
        AccessOccurrence::Always,
    );
}

fn control_and_system_accesses(
    instruction: &Instruction,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    use InstructionForm::*;
    let form = instruction.form();
    match form {
        B | Bc => {
            if form == Bc {
                branch_condition_accesses(instruction, accesses);
            }
            if instruction.modifiers().link {
                write(
                    accesses,
                    Location::SpecialPurposeRegister(SpecialPurposeRegister::Link),
                    AccessOccurrence::Always,
                );
            }
        }
        Bclr | Bcctr => {
            branch_condition_accesses(instruction, accesses);
            // Only a taken branch uses the target. LK writes LR on
            // either path, after sampling the old LR for a taken bclrl.
            read(
                accesses,
                Location::SpecialPurposeRegister(if form == Bclr {
                    SpecialPurposeRegister::Link
                } else {
                    SpecialPurposeRegister::Count
                }),
                if conditional_branch(instruction) {
                    AccessOccurrence::Conditional
                } else {
                    AccessOccurrence::Always
                },
            );
            if instruction.modifiers().link {
                write(
                    accesses,
                    Location::SpecialPurposeRegister(SpecialPurposeRegister::Link),
                    AccessOccurrence::Always,
                );
            }
        }
        Rfi => {
            for register in [
                SpecialPurposeRegister::SaveRestore0,
                SpecialPurposeRegister::SaveRestore1,
            ] {
                read(
                    accesses,
                    Location::SpecialPurposeRegister(register),
                    AccessOccurrence::Always,
                );
            }
            // RFI merges selected SRR1 bits with the current MSR.
            read_write(accesses, Location::Implicit(ImplicitState::MachineState));
        }
        Isync | Sync | Eieio => write(
            accesses,
            Location::Implicit(ImplicitState::MemoryOrdering),
            AccessOccurrence::Always,
        ),
        Tlbie => {
            write(
                accesses,
                Location::Implicit(ImplicitState::Tlb),
                AccessOccurrence::Always,
            );
        }
        Tlbsync => read_write(accesses, Location::Implicit(ImplicitState::Tlb)),
        _ => {}
    }
}

fn branch_condition_accesses(
    instruction: &Instruction,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let options = instruction
        .operands()
        .iter()
        .find_map(|operand| match operand {
            Operand::BranchOptions(options) => Some(*options),
            _ => None,
        });
    if let Some(options) = options {
        if options.value() & 0b0_0100 == 0 {
            read_write(
                accesses,
                Location::SpecialPurposeRegister(SpecialPurposeRegister::Count),
            );
        }
        if options.value() & 0b1_0000 == 0
            && let Some(bit) = instruction
                .operands()
                .iter()
                .find_map(|operand| match operand {
                    Operand::ConditionRegisterBit(bit) => Some(*bit),
                    _ => None,
                })
        {
            read(
                accesses,
                Location::ConditionBit(bit),
                AccessOccurrence::Always,
            );
        }
    }
}

fn exception_entry(accesses: &mut Vec<LocationAccess<Location>>, occurrence: AccessOccurrence) {
    read(
        accesses,
        Location::Implicit(ImplicitState::MachineState),
        occurrence,
    );
    for register in [
        SpecialPurposeRegister::SaveRestore0,
        SpecialPurposeRegister::SaveRestore1,
    ] {
        write(
            accesses,
            Location::SpecialPurposeRegister(register),
            occurrence,
        );
    }
    write(
        accesses,
        Location::Implicit(ImplicitState::MachineState),
        occurrence,
    );
}

fn modifier_accesses(instruction: &Instruction, accesses: &mut Vec<LocationAccess<Location>>) {
    let modifiers = instruction.modifiers();
    // MPCFPE tables 2-6 and 2-1. SO is set only on overflow. CR0
    // receives the final SO, so only the other path copies its input.
    // Subtracting identical operands gives 0 or -1 even with a borrow.
    let can_set_so = modifiers.overflow
        && !(matches!(
            instruction.form(),
            InstructionForm::Subf | InstructionForm::Subfc | InstructionForm::Subfe
        ) && instruction.operands()[1] == instruction.operands()[2]);
    let so = Location::IntegerExceptionField(IntegerExceptionField::SummaryOverflow);
    if modifiers.record || fixed_record_form(instruction.form()) {
        let floating = is_floating_form(instruction.form());
        write(
            accesses,
            Location::ConditionField(
                ConditionRegisterField::new(if floating { 1 } else { 0 }).unwrap(),
            ),
            AccessOccurrence::Always,
        );
        if floating {
            read(
                accesses,
                Location::FloatingStatusField(0),
                AccessOccurrence::Always,
            );
        } else {
            read(
                accesses,
                so,
                if can_set_so {
                    AccessOccurrence::Conditional
                } else {
                    AccessOccurrence::Always
                },
            );
        }
    }
    if modifiers.overflow {
        write(
            accesses,
            Location::IntegerExceptionField(IntegerExceptionField::Overflow),
            AccessOccurrence::Always,
        );
        if can_set_so {
            write(accesses, so, AccessOccurrence::Conditional);
        }
    }
    if xer_carry_input_form(instruction.form()) {
        read(
            accesses,
            Location::IntegerExceptionField(IntegerExceptionField::Carry),
            AccessOccurrence::Always,
        );
    }
    if xer_carry_output_form(instruction.form()) {
        write(
            accesses,
            Location::IntegerExceptionField(IntegerExceptionField::Carry),
            AccessOccurrence::Always,
        );
    }
}

fn read_operand(accesses: &mut Vec<LocationAccess<Location>>, operand: Operand) {
    if let Some(location) = operand_location(operand) {
        read(accesses, location, AccessOccurrence::Always);
    }
}

fn write_operand(accesses: &mut Vec<LocationAccess<Location>>, operand: Operand) {
    if let Some(location) = operand_location(operand) {
        write(accesses, location, AccessOccurrence::Always);
    }
}

fn operand_location(operand: Operand) -> Option<Location> {
    Some(match operand {
        Operand::GeneralRegister(register) => Location::GeneralRegister(register),
        Operand::FloatingRegister(register) => Location::FloatingRegister(register),
        Operand::ConditionRegisterField(field) => Location::ConditionField(field),
        Operand::ConditionRegisterBit(bit) => Location::ConditionBit(bit),
        Operand::SegmentRegister(register) => Location::SegmentRegister(register),
        Operand::SpecialPurposeRegister(register) => Location::SpecialPurposeRegister(register),
        Operand::TimeBaseRegister(register) => Location::TimeBase(register),
        Operand::QuantizationRegister(register) => Location::QuantizationRegister(register),
        Operand::ConditionRegisterMask(_)
        | Operand::FpscrFieldMask(_)
        | Operand::FpscrImmediate(_)
        | Operand::SignedImmediate(_)
        | Operand::UnsignedImmediate(_)
        | Operand::MemoryOffset(_)
        | Operand::BranchTarget(_)
        | Operand::ShiftOrMaskBit(_)
        | Operand::BranchOptions(_)
        | Operand::TrapCondition(_)
        | Operand::StringByteCount(_)
        | Operand::PairedSingleWidth(_) => return None,
    })
}

fn operand_can_be_destination(operand: Operand) -> bool {
    matches!(
        operand,
        Operand::GeneralRegister(_)
            | Operand::FloatingRegister(_)
            | Operand::ConditionRegisterField(_)
            | Operand::ConditionRegisterBit(_)
    )
}

fn is_compare_form(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Cmp
            | InstructionForm::Cmpi
            | InstructionForm::Cmpl
            | InstructionForm::Cmpli
            | InstructionForm::Fcmpo
            | InstructionForm::Fcmpu
            | InstructionForm::PsCmpo0
            | InstructionForm::PsCmpo1
            | InstructionForm::PsCmpu0
            | InstructionForm::PsCmpu1
            | InstructionForm::Mcrf
            | InstructionForm::Mcrxr
            | InstructionForm::Crand
            | InstructionForm::Crandc
            | InstructionForm::Creqv
            | InstructionForm::Crnand
            | InstructionForm::Crnor
            | InstructionForm::Cror
            | InstructionForm::Crorc
            | InstructionForm::Crxor
    )
}

fn is_floating_compare_form(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Fcmpo
            | InstructionForm::Fcmpu
            | InstructionForm::PsCmpo0
            | InstructionForm::PsCmpo1
            | InstructionForm::PsCmpu0
            | InstructionForm::PsCmpu1
    )
}

fn is_floating_form(form: InstructionForm) -> bool {
    use InstructionForm::*;
    updates_floating_status(form)
        || matches!(
            form,
            Fabs | Fmr
                | Fnabs
                | Fneg
                | Fsel
                | Mffs
                | Mtfsb0
                | Mtfsb1
                | Mtfsf
                | Mtfsfi
                | PsAbs
                | PsMerge00
                | PsMerge01
                | PsMerge10
                | PsMerge11
                | PsMr
                | PsNabs
                | PsNeg
                | PsSel
        )
}

fn updates_floating_status(form: InstructionForm) -> bool {
    use InstructionForm::*;
    matches!(
        form,
        Fadd | Fadds
            | Fcmpo
            | Fcmpu
            | Fctiw
            | Fctiwz
            | Fdiv
            | Fdivs
            | Fmadd
            | Fmadds
            | Fmsub
            | Fmsubs
            | Fmul
            | Fmuls
            | Fnmadd
            | Fnmadds
            | Fnmsub
            | Fnmsubs
            | Fres
            | Frsp
            | Frsqrte
            | Fsub
            | Fsubs
            | PsAdd
            | PsCmpo0
            | PsCmpo1
            | PsCmpu0
            | PsCmpu1
            | PsDiv
            | PsMadd
            | PsMadds0
            | PsMadds1
            | PsMsub
            | PsMul
            | PsMuls0
            | PsMuls1
            | PsNmadd
            | PsNmsub
            | PsRes
            | PsRsqrte
            | PsSub
            | PsSum0
            | PsSum1
    )
}

fn fixed_record_form(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Addic_
            | InstructionForm::Andi_
            | InstructionForm::Andis_
            | InstructionForm::Stwcx_
    )
}

fn xer_carry_input_form(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Adde
            | InstructionForm::Addme
            | InstructionForm::Addze
            | InstructionForm::Subfe
            | InstructionForm::Subfme
            | InstructionForm::Subfze
    )
}

fn xer_carry_output_form(form: InstructionForm) -> bool {
    matches!(
        form,
        InstructionForm::Subfic
            | InstructionForm::Addic
            | InstructionForm::Addic_
            | InstructionForm::Addc
            | InstructionForm::Adde
            | InstructionForm::Addme
            | InstructionForm::Addze
            | InstructionForm::Subfc
            | InstructionForm::Subfe
            | InstructionForm::Subfme
            | InstructionForm::Subfze
            | InstructionForm::Sraw
            | InstructionForm::Srawi
    )
}

fn read_write(accesses: &mut Vec<LocationAccess<Location>>, location: Location) {
    read(accesses, location, AccessOccurrence::Always);
    write(accesses, location, AccessOccurrence::Always);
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
