//! Complete native V-series static meaning shared by V30-family exact profiles.

#[cfg(kani)]
mod effects;

#[cfg(kani)]
mod proofs;

use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, ControlTarget, LocationAccess,
    ReferenceKind, StaticReference, StorageRelation,
};

use crate::{
    BitIndex, CallTarget, CodeLocation, Condition, EffectiveAddress, EffectiveAddressBase,
    EncodeError, FloatingPointOperand, Instruction, JmpTarget, LoopCondition, Operand, OperandSize,
    PortAddress, Register8, Register16, SegmentRegister, ShiftCount,
};

/// Interrupt acceptance after EI and segment-register transfers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InterruptState {
    /// Maskable interrupts are accepted at ordinary instruction boundaries.
    Enabled,
    /// IF is clear.
    Disabled,
    /// STI has set IF, but recognition begins after the following instruction.
    EnableAfterNextInstruction,
    /// IE is set and an SS load delays recognition for one instruction.
    InhibitedAfterStackSegmentLoad,
    /// IE is set and another V30 segment transfer delays recognition.
    InhibitedAfterSegmentTransfer,
    /// A segment transfer delays recognition while IE remains clear.
    InhibitedWithFlagClear,
    /// A segment transfer delays recognition with an unknown IE.
    InhibitedWithUnknownFlag,
    /// V30MZ EI set IE, but the previous IE and thus the delay are unknown.
    EnableTimingUnknown,
    /// V30MZ POP PSW with IE initially clear. INT remains masked at this
    /// boundary for either value of the restored IE.
    InhibitedAfterFlagsRestore,
    /// A FLAGS restore made the state unavailable.
    Unknown,
}

impl InterruptState {
    /// The architectural IE bit, independent of any recognition delay.
    pub const fn enable_flag(self) -> Option<bool> {
        match self {
            Self::Disabled | Self::InhibitedWithFlagClear => Some(false),
            Self::Unknown | Self::InhibitedWithUnknownFlag | Self::InhibitedAfterFlagsRestore => {
                None
            }
            Self::Enabled
            | Self::EnableAfterNextInstruction
            | Self::InhibitedAfterStackSegmentLoad
            | Self::InhibitedAfterSegmentTransfer
            | Self::EnableTimingUnknown => Some(true),
        }
    }

    /// Whether IE and the instruction delay permit INT at this boundary.
    /// An actual request and its delivery are outside the model.
    pub const fn accepts_maskable(self) -> Option<bool> {
        match self {
            Self::Enabled => Some(true),
            Self::Unknown | Self::EnableTimingUnknown => None,
            _ => Some(false),
        }
    }

    /// State after an instruction that neither changes IE nor inhibits recognition.
    pub const fn after_ordinary_instruction(self) -> Self {
        match self.enable_flag() {
            Some(false) => Self::Disabled,
            None => Self::Unknown,
            Some(true) => Self::Enabled,
        }
    }

    fn after_segment_transfer(self, loads_ss: bool) -> Self {
        match self.enable_flag() {
            Some(false) => Self::InhibitedWithFlagClear,
            None => Self::InhibitedWithUnknownFlag,
            _ if loads_ss => Self::InhibitedAfterStackSegmentLoad,
            _ => Self::InhibitedAfterSegmentTransfer,
        }
    }
}

/// Placed native V-series instruction and minimal successor state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalysisPoint {
    /// Segmented architectural code location.
    pub location: CodeLocation,
    /// Known interrupt-acceptance state.
    pub interrupt_state: InterruptState,
}

impl AnalysisPoint {
    /// Constructs a native V-series static-analysis point.
    pub const fn new(location: CodeLocation, interrupt_state: InterruptState) -> Self {
        Self {
            location,
            interrupt_state,
        }
    }
}

/// Runtime-derived native V-series control destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndirectTarget {
    /// Near destination read through a register or memory operand.
    Near(Operand),
    /// Far destination read from an m16:16 pointer.
    Far(EffectiveAddress),
    /// Near return offset popped from SS:SP.
    NearReturn,
    /// Far return CS:IP popped from SS:SP.
    FarReturn,
    /// Interrupt return FLAGS and CS:IP popped from SS:SP.
    InterruptReturn,
    /// Handler CS:IP read from one interrupt-vector-table entry.
    InterruptVector {
        /// Interrupt number.
        vector: u8,
        /// First byte of the four-byte vector entry.
        table_offset: u16,
    },
    /// BRKEM vector interpreted by the 8080-emulation profile.
    EmulationVector(u8),
}

/// Native V-series synchronous boundary, wait, or profile-exit reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// Divide error, interrupt 0.
    DivideError,
    /// BOUND range exception, interrupt 5.
    BoundRange,
    /// Software interrupt.
    Interrupt(u8),
    /// Conditional overflow interrupt 4.
    Overflow,
    /// Halt until an external interrupt or reset.
    Halt,
    /// WAIT synchronization with the external numeric processor.
    NumericProcessorWait,
    /// Exit from native V30 decoding through BRKEM.
    EmulationMode(u8),
}

/// Individually meaningful FLAGS bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Flag {
    /// Carry flag CF.
    Carry,
    /// Parity flag PF.
    Parity,
    /// Auxiliary-carry flag AF.
    AuxiliaryCarry,
    /// Zero flag ZF.
    Zero,
    /// Sign flag SF.
    Sign,
    /// Trap flag TF.
    Trap,
    /// Interrupt-enable flag IF.
    InterruptEnable,
    /// Direction flag DF.
    Direction,
    /// Overflow flag OF.
    Overflow,
    /// Native/emulation mode flag MD.
    Mode,
}

/// Segment storage selected for a symbolic memory location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SegmentSelection {
    /// Runtime value of a segment register.
    Register(SegmentRegister),
    /// Current code segment, known from placement.
    CurrentCode(u16),
    /// Fixed zero segment used by the interrupt vector table.
    Zero,
}

/// Symbolic 16-bit offset within a native V-series segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OffsetAddress {
    /// Absolute sixteen-bit displacement-only offset.
    Direct(u16),
    /// 8086 ModR/M base expression plus signed displacement.
    Effective {
        /// Typed base expression.
        base: EffectiveAddressBase,
        /// Signed displacement.
        displacement: i16,
    },
    /// Offset held in one register, used by strings.
    Register(Register16),
    /// XLAT offset formed from BX and unsigned AL.
    Xlat,
    /// The incoming SP, as used by a pop.
    Stack,
    /// First byte at the incoming SP plus a signed byte displacement.
    /// A push has a negative displacement equal to the negated byte count.
    StackRelative(i16),
}

/// Symbolic native V-series memory storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryLocation {
    /// Selected segment source.
    pub segment: SegmentSelection,
    /// Offset expression within the segment.
    pub offset: OffsetAddress,
    /// Contiguous transfer width in bytes.
    pub byte_len: u8,
}

/// Symbolic I/O port storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortLocation {
    /// Immediate eight-bit port number.
    Immediate(u8),
    /// Runtime sixteen-bit port number in DX.
    DataRegisterDx,
}

/// External numeric-processor command family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExternalProcessorFamily {
    /// 8087-compatible ESC command.
    Escape,
    /// NEC FPO2 command.
    Fpo2,
}

/// Architectural native V-series storage or externally visible resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// Entire sixteen-bit general register.
    Register16(Register16),
    /// Low or high byte register view.
    Register8(Register8),
    /// Segment register storage.
    SegmentRegister(SegmentRegister),
    /// Entire FLAGS word.
    Flags,
    /// One FLAGS bit.
    Flag(Flag),
    /// MD write-enable state between BRKEM and RETEM. Separate from PSW bit 15.
    ModeWriteEnable,
    /// Symbolic segmented memory storage.
    Memory(MemoryLocation),
    /// Symbolic I/O port storage and width.
    Port {
        /// Port-number rule.
        port: PortLocation,
        /// Transfer width in bytes.
        byte_len: u8,
    },
    /// Command handed to an external numeric processor.
    ExternalProcessorCommand {
        /// Command namespace.
        family: ExternalProcessorFamily,
        /// Checked operation selector.
        operation: u8,
        /// External register or memory operand descriptor.
        operand: FloatingPointOperand,
    },
    /// Bus-lock state asserted by the LOCK prefix.
    BusLock,
}

/// Statically resolved non-control native V-series reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Contiguous I/O bytes starting at an immediate port number.
    Port {
        /// Encoded start port, zero-extended in the I/O address space.
        port: u8,
        /// Number of bytes transferred.
        byte_len: u8,
    },
    /// Segmented direct memory range.
    Memory {
        /// Segment source.
        segment: SegmentSelection,
        /// First offset.
        offset: u16,
        /// Contiguous byte count.
        byte_len: u8,
    },
    /// Sixteen-bit offset produced by LEA without a segment or memory access.
    Offset(u16),
}

/// Failure to form sound native V-series static facts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SemanticError {
    /// NEC 16-bit V Series, POLL, p. 117.
    #[error("BUSLOCK must not immediately precede POLL on V30")]
    BusLockBeforePoll,
    /// The typed instruction is not executable in the selected base profile.
    #[error(transparent)]
    Encode(#[from] EncodeError),
}

/// Shared control-flow result specialized with native V-series vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<AnalysisPoint, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with native V-series vocabulary.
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
    let byte_len = crate::encode_bytes(instruction)?.len();
    for_extent(instruction, at, byte_len)
}

// The decoder and encoder each establish a nonempty instruction extent.
// Redundant prefixes and wider displacements affect the former only.
pub(crate) fn for_extent(
    instruction: &Instruction,
    at: AnalysisPoint,
    byte_len: usize,
) -> Result<InstructionSemantics, SemanticError> {
    if matches!(instruction, Instruction::BusLock(inner) if matches!(inner.as_ref(),Instruction::Wait))
    {
        return Err(SemanticError::BusLockBeforePoll);
    }
    let next = successor(instruction, at, advance(at.location, byte_len));
    let mut accesses = Vec::new();
    let mut references = Vec::new();
    instruction_accesses(
        instruction,
        at,
        None,
        AccessOccurrence::Always,
        &mut accesses,
        &mut references,
    );
    Ok(InstructionSemantics {
        control_flow: control_flow(instruction, at, next),
        location_accesses: accesses,
        static_references: references,
    })
}

fn successor(
    instruction: &Instruction,
    mut at: AnalysisPoint,
    location: CodeLocation,
) -> AnalysisPoint {
    let state = at.interrupt_state;
    let instruction = unwrap_prefixes(instruction);
    at.interrupt_state = match instruction {
        Instruction::Cli => InterruptState::Disabled,
        Instruction::Sti => InterruptState::EnableAfterNextInstruction,
        // V Series MOV format (1), p. 98 and POP p. 118. Either
        // direction of MOV with a segment register delays recognition.
        Instruction::Pop {
            dest: Operand::Sreg(segment),
        }
        | Instruction::Mov {
            dest: Operand::Sreg(segment),
            ..
        } => state.after_segment_transfer(*segment == SegmentRegister::SS),
        Instruction::Mov {
            src: Operand::Sreg(_),
            ..
        } => state.after_segment_transfer(false),
        Instruction::Popf | Instruction::Iret => InterruptState::Unknown,
        _ => state.after_ordinary_instruction(),
    };
    at.location = location;
    at
}

fn unwrap_prefixes(mut instruction: &Instruction) -> &Instruction {
    loop {
        instruction = match instruction {
            Instruction::Rep(inner)
            | Instruction::Repne(inner)
            | Instruction::Repc(inner)
            | Instruction::Repnc(inner)
            | Instruction::BusLock(inner)
            | Instruction::SegmentOverride {
                instruction: inner, ..
            } => inner,
            _ => return instruction,
        };
    }
}

fn direct(at: AnalysisPoint, location: CodeLocation) -> AnalysisPoint {
    AnalysisPoint { location, ..at }
}

fn trap_flow(kind: Boundary, vector: u8, next: AnalysisPoint, conditional: bool) -> ControlFlow {
    ControlFlow {
        action: ControlAction::Boundary(ControlBoundary::Trap {
            kind,
            target: Some(ControlTarget::Indirect(IndirectTarget::InterruptVector {
                vector,
                table_offset: u16::from(vector) * 4,
            })),
            resume: Some(next),
        }),
        fallthrough: conditional.then_some(next),
        delay_slot: None,
    }
}

fn control_flow(instruction: &Instruction, at: AnalysisPoint, next: AnalysisPoint) -> ControlFlow {
    match instruction {
        Instruction::Rep(_)
        | Instruction::Repne(_)
        | Instruction::Repc(_)
        | Instruction::Repnc(_) => ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(direct(next, at.location)),
            },
            fallthrough: Some(next),
            delay_slot: None,
        },
        Instruction::BusLock(inner)
        | Instruction::SegmentOverride {
            instruction: inner, ..
        } => control_flow(inner, at, next),
        Instruction::Jcc { target, .. } | Instruction::Loop { target, .. } => ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(direct(
                    next,
                    relative_target(next.location, i32::from(*target)),
                )),
            },
            fallthrough: Some(next),
            delay_slot: None,
        },
        Instruction::Jmp { target } => ControlFlow {
            action: ControlAction::Transfer {
                target: jump_target(target, next),
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Call { target } => ControlFlow {
            action: ControlAction::LinkedTransfer {
                target: call_target(target, next),
                return_site: next,
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Ret { .. } => ControlFlow {
            action: ControlAction::Return {
                target: IndirectTarget::NearReturn,
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Retf { .. } => ControlFlow {
            action: ControlAction::Return {
                target: IndirectTarget::FarReturn,
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Iret => ControlFlow {
            action: ControlAction::ExceptionReturn {
                target: IndirectTarget::InterruptReturn,
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Int { vector } => {
            trap_flow(Boundary::Interrupt(*vector), *vector, next, false)
        }
        Instruction::Into => trap_flow(Boundary::Overflow, 4, next, true),
        Instruction::Bound { .. } => trap_flow(Boundary::BoundRange, 5, next, true),
        Instruction::Div { .. } | Instruction::Idiv { .. } => {
            trap_flow(Boundary::DivideError, 0, next, true)
        }
        Instruction::Hlt => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Wait {
                kind: Boundary::Halt,
                resume: next,
            }),
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Wait => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Wait {
                kind: Boundary::NumericProcessorWait,
                resume: next,
            }),
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Brkem { vector } => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::ProfileExit {
                kind: Boundary::EmulationMode(*vector),
                target: Some(ControlTarget::Indirect(IndirectTarget::EmulationVector(
                    *vector,
                ))),
            }),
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

fn jump_target(
    target: &JmpTarget,
    next: AnalysisPoint,
) -> ControlTarget<AnalysisPoint, IndirectTarget> {
    match target {
        JmpTarget::Rel8(displacement) => ControlTarget::Direct(direct(
            next,
            relative_target(next.location, i32::from(*displacement)),
        )),
        JmpTarget::Rel16(displacement) => ControlTarget::Direct(direct(
            next,
            relative_target(next.location, i32::from(*displacement)),
        )),
        JmpTarget::Far { seg, off } => ControlTarget::Direct(direct(
            next,
            CodeLocation {
                seg: *seg,
                off: *off,
            },
        )),
        JmpTarget::IndirectNear(operand) => {
            ControlTarget::Indirect(IndirectTarget::Near(operand.clone()))
        }
        JmpTarget::IndirectFar(memory) => ControlTarget::Indirect(IndirectTarget::Far(*memory)),
    }
}

fn call_target(
    target: &CallTarget,
    next: AnalysisPoint,
) -> ControlTarget<AnalysisPoint, IndirectTarget> {
    match target {
        CallTarget::Rel16(displacement) => ControlTarget::Direct(direct(
            next,
            relative_target(next.location, i32::from(*displacement)),
        )),
        CallTarget::Far { seg, off } => ControlTarget::Direct(direct(
            next,
            CodeLocation {
                seg: *seg,
                off: *off,
            },
        )),
        CallTarget::IndirectNear(operand) => {
            ControlTarget::Indirect(IndirectTarget::Near(operand.clone()))
        }
        CallTarget::IndirectFar(memory) => ControlTarget::Indirect(IndirectTarget::Far(*memory)),
    }
}

#[allow(clippy::too_many_arguments)]
fn instruction_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    use Instruction::*;
    match instruction {
        SegmentOverride {
            segment,
            instruction,
        } => instruction_accesses(
            instruction,
            at,
            Some(*segment),
            occurrence,
            accesses,
            references,
        ),
        BusLock(instruction) => {
            access(accesses, Location::BusLock, AccessKind::Write, occurrence);
            instruction_accesses(
                instruction,
                at,
                segment_override,
                occurrence,
                accesses,
                references,
            );
        }
        Rep(inner) | Repne(inner) | Repc(inner) | Repnc(inner) => {
            // The initial count guards the first iteration. A comparison
            // produces the Z or CY used to decide whether to repeat.
            read_register16(accesses, Register16::CX, AccessOccurrence::Always);
            write_register16(accesses, Register16::CX, AccessOccurrence::Conditional);
            instruction_accesses(
                inner,
                at,
                segment_override,
                AccessOccurrence::Conditional,
                accesses,
                references,
            );
        }
        Mov { dest, src } => {
            read_operand(src, at, segment_override, occurrence, accesses, references);
            write_operand(dest, at, segment_override, occurrence, accesses, references);
        }
        Lea { dest, src } => {
            offset_inputs(*src, occurrence, accesses);
            add_direct_reference(
                src,
                at,
                segment_override,
                ReferenceKind::Address,
                references,
            );
            write_register16(accesses, *dest, occurrence);
        }
        Les { dest, src } | Lds { dest, src } => {
            read_memory_width(
                *src,
                4,
                at,
                segment_override,
                occurrence,
                accesses,
                references,
            );
            write_register16(accesses, *dest, occurrence);
            write(
                accesses,
                Location::SegmentRegister(if matches!(instruction, Les { .. }) {
                    SegmentRegister::ES
                } else {
                    SegmentRegister::DS
                }),
                occurrence,
            );
        }
        Xchg { a, b } => {
            read_write_operand(a, at, segment_override, occurrence, accesses, references);
            read_write_operand(b, at, segment_override, occurrence, accesses, references);
        }
        Push { src } => {
            read_operand(src, at, segment_override, occurrence, accesses, references);
            push_stack(2, occurrence, accesses);
        }
        Pop { dest } => {
            pop_stack(2, occurrence, accesses);
            write_operand(dest, at, segment_override, occurrence, accesses, references);
        }
        Pusha => {
            for register in all_register16() {
                read_register16(accesses, register, occurrence);
            }
            push_stack(16, occurrence, accesses);
        }
        Popa => {
            // POP R, p. 118. The saved SP word at SS:[SP+6] is skipped.
            pop_stack(6, occurrence, accesses);
            read(
                accesses,
                stack_memory(OffsetAddress::StackRelative(8), 8),
                occurrence,
            );
            for register in [
                Register16::AX,
                Register16::CX,
                Register16::DX,
                Register16::BX,
                Register16::BP,
                Register16::SI,
                Register16::DI,
            ] {
                write_register16(accesses, register, occurrence);
            }
        }
        Bound { index, bounds } => {
            read_register16(accesses, *index, occurrence);
            read_memory_width(
                *bounds,
                4,
                at,
                segment_override,
                occurrence,
                accesses,
                references,
            );
            exception_accesses(
                SavedPsw::Incoming,
                5,
                AccessOccurrence::Conditional,
                accesses,
                references,
            );
        }
        Add { dest, src }
        | Sub { dest, src }
        | And { dest, src }
        | Or { dest, src }
        | Xor { dest, src } => {
            read_operand(src, at, segment_override, occurrence, accesses, references);
            read_write_operand(dest, at, segment_override, occurrence, accesses, references);
            // An undefined AC also invalidates the previous flag value.
            write_arithmetic_flags(accesses, occurrence);
        }
        Adc { dest, src } | Sbb { dest, src } => {
            read_flag(accesses, Flag::Carry, occurrence);
            read_operand(src, at, segment_override, occurrence, accesses, references);
            read_write_operand(dest, at, segment_override, occurrence, accesses, references);
            write_arithmetic_flags(accesses, occurrence);
        }
        Cmp { a, b } => {
            read_operand(a, at, segment_override, occurrence, accesses, references);
            read_operand(b, at, segment_override, occurrence, accesses, references);
            write_arithmetic_flags(accesses, occurrence);
        }
        Test { a, b } => {
            read_operand(a, at, segment_override, occurrence, accesses, references);
            read_operand(b, at, segment_override, occurrence, accesses, references);
            write_arithmetic_flags(accesses, occurrence);
        }
        Inc { dest } | Dec { dest } => {
            read_write_operand(dest, at, segment_override, occurrence, accesses, references);
            write_inc_dec_flags(accesses, occurrence);
        }
        Neg { dest } => {
            read_write_operand(dest, at, segment_override, occurrence, accesses, references);
            write_arithmetic_flags(accesses, occurrence);
        }
        Not { dest } => {
            read_write_operand(dest, at, segment_override, occurrence, accesses, references)
        }
        Mul { src } | Imul { src } => {
            read_operand(src, at, segment_override, occurrence, accesses, references);
            implicit_multiply(src, occurrence, accesses);
            write_arithmetic_flags(accesses, occurrence);
        }
        ImulImmediate { dest, src, .. } => {
            read_operand(src, at, segment_override, occurrence, accesses, references);
            write_register16(accesses, *dest, occurrence);
            write_arithmetic_flags(accesses, occurrence);
        }
        Div { src } | Idiv { src } => {
            read_operand(src, at, segment_override, occurrence, accesses, references);
            implicit_divide(src, occurrence, accesses);
            // Both the success and the error path replace the arithmetic flags.
            // An explicit BRK 0 saves the incoming flags instead.
            write_arithmetic_flags(accesses, occurrence);
            exception_accesses(
                SavedPsw::AfterDivide,
                0,
                AccessOccurrence::Conditional,
                accesses,
                references,
            );
        }
        Shl { dest, count }
        | Shr { dest, count }
        | Sar { dest, count }
        | Rol { dest, count }
        | Ror { dest, count }
        | Rcl { dest, count }
        | Rcr { dest, count } => {
            if matches!(count, ShiftCount::Cl) {
                read_register8(accesses, Register8::CL, occurrence);
            }
            read_operand(dest, at, segment_override, occurrence, accesses, references);
            // V30 uses all eight count bits. A zero still fetches the operand.
            let effect = match count {
                ShiftCount::Imm8(0) => return,
                ShiftCount::Cl => AccessOccurrence::Conditional,
                _ => occurrence,
            };
            if matches!(instruction, Rcl { .. } | Rcr { .. }) {
                read_flag(accesses, Flag::Carry, effect);
            }
            write_operand(dest, at, segment_override, effect, accesses, references);
            if matches!(
                instruction,
                Rol { .. } | Ror { .. } | Rcl { .. } | Rcr { .. }
            ) {
                write_flag(accesses, Flag::Carry, effect);
                write_flag(accesses, Flag::Overflow, effect);
            } else {
                write_arithmetic_flags(accesses, effect);
            }
        }
        Jcc { cond, .. } => read_condition(accesses, *cond, occurrence),
        Loop { condition, .. } => {
            read_register16(accesses, Register16::CX, occurrence);
            write_register16(accesses, Register16::CX, occurrence);
            if matches!(condition, LoopCondition::Equal | LoopCondition::NotEqual) {
                read_flag(accesses, Flag::Zero, occurrence);
            }
        }
        Jmp { target } => {
            read_jump_target(
                target,
                at,
                segment_override,
                occurrence,
                accesses,
                references,
            );
            if matches!(target, JmpTarget::Far { .. } | JmpTarget::IndirectFar(_)) {
                write(
                    accesses,
                    Location::SegmentRegister(SegmentRegister::CS),
                    occurrence,
                );
            }
        }
        Call { target } => {
            read_call_target(
                target,
                at,
                segment_override,
                occurrence,
                accesses,
                references,
            );
            if matches!(target, CallTarget::Far { .. } | CallTarget::IndirectFar(_)) {
                read(
                    accesses,
                    Location::SegmentRegister(SegmentRegister::CS),
                    occurrence,
                );
                push_stack(4, occurrence, accesses);
                write(
                    accesses,
                    Location::SegmentRegister(SegmentRegister::CS),
                    occurrence,
                );
            } else {
                push_stack(2, occurrence, accesses);
            }
        }
        Ret { .. } => pop_stack(2, occurrence, accesses),
        Retf { .. } => {
            pop_stack(4, occurrence, accesses);
            write(
                accesses,
                Location::SegmentRegister(SegmentRegister::CS),
                occurrence,
            );
        }
        Int { vector } => exception_accesses(
            SavedPsw::Incoming,
            *vector,
            occurrence,
            accesses,
            references,
        ),
        Into => {
            read_flag(accesses, Flag::Overflow, occurrence);
            exception_accesses(
                SavedPsw::OnOverflow,
                4,
                AccessOccurrence::Conditional,
                accesses,
                references,
            );
        }
        Iret => {
            pop_stack(6, occurrence, accesses);
            write(
                accesses,
                Location::SegmentRegister(SegmentRegister::CS),
                occurrence,
            );
            restore_psw(accesses, occurrence);
        }
        InAl { port } => {
            access_port(*port, 1, AccessKind::Read, occurrence, accesses, references);
            write_register8(accesses, Register8::AL, occurrence);
        }
        InAx { port } => {
            access_port(*port, 2, AccessKind::Read, occurrence, accesses, references);
            write_register16(accesses, Register16::AX, occurrence);
        }
        OutAl { port } => {
            read_register8(accesses, Register8::AL, occurrence);
            access_port(
                *port,
                1,
                AccessKind::Write,
                occurrence,
                accesses,
                references,
            );
        }
        OutAx { port } => {
            read_register16(accesses, Register16::AX, occurrence);
            access_port(
                *port,
                2,
                AccessKind::Write,
                occurrence,
                accesses,
                references,
            );
        }
        Insb => string_input(1, occurrence, accesses),
        Insw => string_input(2, occurrence, accesses),
        Outsb => string_output(1, at, segment_override, occurrence, accesses),
        Outsw => string_output(2, at, segment_override, occurrence, accesses),
        Movsb => string_move(1, at, segment_override, occurrence, accesses),
        Movsw => string_move(2, at, segment_override, occurrence, accesses),
        Lodsb => string_load(1, at, segment_override, occurrence, accesses),
        Lodsw => string_load(2, at, segment_override, occurrence, accesses),
        Stosb => string_store(1, occurrence, accesses),
        Stosw => string_store(2, occurrence, accesses),
        Cmpsb => string_compare(1, at, segment_override, occurrence, accesses),
        Cmpsw => string_compare(2, at, segment_override, occurrence, accesses),
        Scasb => string_scan(1, occurrence, accesses),
        Scasw => string_scan(2, occurrence, accesses),
        Nop | Hlt | Wait => {}
        Brkem { vector } => {
            // NEC p. 44. BRKEM changes MD, without the IF/TF clears of BRK.
            interrupt_frame(
                SavedPsw::Incoming,
                *vector,
                occurrence,
                accesses,
                references,
            );
            write(accesses, Location::ModeWriteEnable, occurrence);
            write_flag(accesses, Flag::Mode, occurrence);
        }
        Xlat => {
            read_register16(accesses, Register16::BX, occurrence);
            read_register8(accesses, Register8::AL, occurrence);
            read(
                accesses,
                Location::SegmentRegister(segment_override.unwrap_or(SegmentRegister::DS)),
                occurrence,
            );
            read(
                accesses,
                Location::Memory(MemoryLocation {
                    segment: segment_selection(segment_override.unwrap_or(SegmentRegister::DS), at),
                    offset: OffsetAddress::Xlat,
                    byte_len: 1,
                }),
                occurrence,
            );
            write_register8(accesses, Register8::AL, occurrence);
        }
        Pushf => {
            save_psw(accesses, SavedPsw::Incoming, occurrence);
            push_stack(2, occurrence, accesses);
        }
        Popf => {
            pop_stack(2, occurrence, accesses);
            restore_psw(accesses, occurrence);
        }
        Sahf => {
            read_register8(accesses, Register8::AH, occurrence);
            for flag in [
                Flag::Sign,
                Flag::Zero,
                Flag::AuxiliaryCarry,
                Flag::Parity,
                Flag::Carry,
            ] {
                write_flag(accesses, flag, occurrence);
            }
        }
        Lahf => {
            for flag in [
                Flag::Sign,
                Flag::Zero,
                Flag::AuxiliaryCarry,
                Flag::Parity,
                Flag::Carry,
            ] {
                read_flag(accesses, flag, occurrence);
            }
            write_register8(accesses, Register8::AH, occurrence);
        }
        Cmc => {
            read_flag(accesses, Flag::Carry, occurrence);
            write_flag(accesses, Flag::Carry, occurrence);
        }
        Clc | Stc => write_flag(accesses, Flag::Carry, occurrence),
        Cli | Sti => write_flag(accesses, Flag::InterruptEnable, occurrence),
        Cld | Std => write_flag(accesses, Flag::Direction, occurrence),
        Cbw => {
            read_register8(accesses, Register8::AL, occurrence);
            write_register8(accesses, Register8::AH, occurrence);
        }
        Cwd => {
            read_register16(accesses, Register16::AX, occurrence);
            write_register16(accesses, Register16::DX, occurrence);
        }
        Aaa | Aas => {
            read_write_register8(accesses, Register8::AL, occurrence);
            read_write_register8(accesses, Register8::AH, AccessOccurrence::Conditional);
            read_flag(accesses, Flag::AuxiliaryCarry, occurrence);
            write_arithmetic_flags(accesses, occurrence);
        }
        Daa | Das => {
            read_write_register8(accesses, Register8::AL, occurrence);
            read_flag(accesses, Flag::AuxiliaryCarry, occurrence);
            read_flag(accesses, Flag::Carry, occurrence);
            write_arithmetic_flags(accesses, occurrence);
        }
        Aam { .. } => {
            // Native V30 captures, SingleStepTests/v30 2ba1d259,
            // D4.MOO.gz. Even D4 00 continues and writes AX. The MZ
            // profile handles its distinct zero divisor at entry.
            read_register8(accesses, Register8::AL, occurrence);
            write_register16(accesses, Register16::AX, occurrence);
            write_arithmetic_flags(accesses, occurrence);
        }
        Aad { .. } => {
            read_register16(accesses, Register16::AX, occurrence);
            write_register16(accesses, Register16::AX, occurrence);
            write_arithmetic_flags(accesses, occurrence);
        }
        Enter {
            frame_size: _,
            nesting_level,
        } => enter(*nesting_level, occurrence, accesses),
        Leave => {
            // DISPOSE assigns SP from BP before reading the saved BP.
            read_register16(accesses, Register16::BP, occurrence);
            read(
                accesses,
                Location::SegmentRegister(SegmentRegister::SS),
                occurrence,
            );
            read(accesses, frame_memory(0, 2), occurrence);
            write_register16(accesses, Register16::SP, occurrence);
            write_register16(accesses, Register16::BP, occurrence);
        }
        Esc { operation, operand } => external_processor(
            ExternalProcessorFamily::Escape,
            operation.value(),
            operand,
            at,
            segment_override,
            occurrence,
            accesses,
        ),
        Fpo2 { operation, operand } => external_processor(
            ExternalProcessorFamily::Fpo2,
            operation.value(),
            operand,
            at,
            segment_override,
            occurrence,
            accesses,
        ),
        Add4s | Sub4s | Cmp4s => {
            packed_bcd_string(
                !matches!(instruction, Cmp4s),
                at,
                segment_override,
                occurrence,
                accesses,
            );
            write_arithmetic_flags(accesses, occurrence);
        }
        Rol4 { rm } | Ror4 { rm } => {
            read_write_register8(accesses, Register8::AL, occurrence);
            read_write_operand(rm, at, segment_override, occurrence, accesses, references);
        }
        Ins { .. } | Ext { .. } | InsImm { .. } | ExtImm { .. } => {
            bit_field_accesses(instruction, at, segment_override, occurrence, accesses);
            // NEC pp. 81 and 92 mark all six results undefined.
            write_arithmetic_flags(accesses, occurrence);
        }
        Test1 { target, bit }
        | Clr1 { target, bit }
        | Set1 { target, bit }
        | Not1 { target, bit } => {
            if matches!(bit, BitIndex::Cl) {
                read_register8(accesses, Register8::CL, occurrence);
            }
            read_operand(
                target,
                at,
                segment_override,
                occurrence,
                accesses,
                references,
            );
            if !matches!(instruction, Test1 { .. }) {
                write_operand(
                    target,
                    at,
                    segment_override,
                    occurrence,
                    accesses,
                    references,
                );
            } else {
                // TEST1 updates Z, clears CY/V and leaves AC/P/S undefined.
                write_arithmetic_flags(accesses, occurrence);
            }
        }
        Unknown { .. } => unreachable!("public static semantics rejects raw bytes during encoding"),
    }
}

fn operand_size(operand: &Operand) -> Option<u8> {
    match operand {
        Operand::Reg8(_) | Operand::Imm8(_) => Some(1),
        Operand::Reg16(_) | Operand::Sreg(_) | Operand::Imm16(_) => Some(2),
        Operand::Mem(memory) => Some(size_bytes(memory.size())),
        Operand::Rel8(_) | Operand::Rel16(_) | Operand::Far { .. } => None,
    }
}

fn size_bytes(size: OperandSize) -> u8 {
    match size {
        OperandSize::Byte => 1,
        OperandSize::Word => 2,
    }
}

fn read_operand(
    operand: &Operand,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match operand {
        Operand::Reg8(register) => read_register8(accesses, *register, occurrence),
        Operand::Reg16(register) => read_register16(accesses, *register, occurrence),
        Operand::Sreg(register) => read(accesses, Location::SegmentRegister(*register), occurrence),
        Operand::Mem(memory) => read_memory_width(
            *memory,
            size_bytes(memory.size()),
            at,
            segment_override,
            occurrence,
            accesses,
            references,
        ),
        Operand::Imm8(_)
        | Operand::Imm16(_)
        | Operand::Rel8(_)
        | Operand::Rel16(_)
        | Operand::Far { .. } => {}
    }
}

fn write_operand(
    operand: &Operand,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match operand {
        Operand::Reg8(register) => write_register8(accesses, *register, occurrence),
        Operand::Reg16(register) => write_register16(accesses, *register, occurrence),
        Operand::Sreg(register) => {
            write(accesses, Location::SegmentRegister(*register), occurrence)
        }
        Operand::Mem(memory) => write_memory_width(
            *memory,
            size_bytes(memory.size()),
            at,
            segment_override,
            occurrence,
            accesses,
            references,
        ),
        Operand::Imm8(_)
        | Operand::Imm16(_)
        | Operand::Rel8(_)
        | Operand::Rel16(_)
        | Operand::Far { .. } => {}
    }
}

fn read_write_operand(
    operand: &Operand,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    read_operand(
        operand,
        at,
        segment_override,
        occurrence,
        accesses,
        references,
    );
    write_operand(
        operand,
        at,
        segment_override,
        occurrence,
        accesses,
        references,
    );
}

fn default_segment(base: EffectiveAddressBase) -> SegmentRegister {
    match base {
        EffectiveAddressBase::BpSi | EffectiveAddressBase::BpDi | EffectiveAddressBase::Bp => {
            SegmentRegister::SS
        }
        _ => SegmentRegister::DS,
    }
}

fn segment_selection(segment: SegmentRegister, at: AnalysisPoint) -> SegmentSelection {
    if segment == SegmentRegister::CS {
        SegmentSelection::CurrentCode(at.location.seg)
    } else {
        SegmentSelection::Register(segment)
    }
}

fn memory_location(
    memory: EffectiveAddress,
    byte_len: u8,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
) -> MemoryLocation {
    let segment = memory
        .segment()
        .or(segment_override)
        .unwrap_or_else(|| default_segment(memory.base()));
    let offset = match memory.displacement() {
        crate::EffectiveAddressDisplacement::Absolute(address) => OffsetAddress::Direct(address),
        crate::EffectiveAddressDisplacement::Signed(displacement) => OffsetAddress::Effective {
            base: memory.base(),
            displacement,
        },
    };
    MemoryLocation {
        segment: segment_selection(segment, at),
        offset,
        byte_len,
    }
}

fn address_inputs(
    memory: EffectiveAddress,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let segment = memory
        .segment()
        .or(segment_override)
        .unwrap_or_else(|| default_segment(memory.base()));
    read(accesses, Location::SegmentRegister(segment), occurrence);
    for register in base_registers(memory.base()) {
        read_register16(accesses, *register, occurrence);
    }
    let _ = at;
}

fn offset_inputs(
    memory: EffectiveAddress,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    for register in base_registers(memory.base()) {
        read_register16(accesses, *register, occurrence);
    }
}

/// General registers read to form a native effective offset. A direct
/// displacement has no register inputs. Segment selection is separate.
pub fn base_registers(base: EffectiveAddressBase) -> &'static [Register16] {
    match base {
        EffectiveAddressBase::BxSi => &[Register16::BX, Register16::SI],
        EffectiveAddressBase::BxDi => &[Register16::BX, Register16::DI],
        EffectiveAddressBase::BpSi => &[Register16::BP, Register16::SI],
        EffectiveAddressBase::BpDi => &[Register16::BP, Register16::DI],
        EffectiveAddressBase::Si => &[Register16::SI],
        EffectiveAddressBase::Di => &[Register16::DI],
        EffectiveAddressBase::Bp => &[Register16::BP],
        EffectiveAddressBase::Bx => &[Register16::BX],
        EffectiveAddressBase::Direct => &[],
    }
}

#[allow(clippy::too_many_arguments)]
fn read_memory_width(
    memory: EffectiveAddress,
    byte_len: u8,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    address_inputs(memory, at, segment_override, occurrence, accesses);
    let location = memory_location(memory, byte_len, at, segment_override);
    read(accesses, Location::Memory(location), occurrence);
    add_memory_reference(location, ReferenceKind::Read, occurrence, references);
}

#[allow(clippy::too_many_arguments)]
fn write_memory_width(
    memory: EffectiveAddress,
    byte_len: u8,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let location = memory_location(memory, byte_len, at, segment_override);
    // A count-controlled writeback reuses the address from the fetch.
    if occurrence == AccessOccurrence::Always
        || !accesses.contains(&LocationAccess {
            location: Location::Memory(location),
            kind: AccessKind::Read,
            occurrence: AccessOccurrence::Always,
        })
    {
        address_inputs(memory, at, segment_override, occurrence, accesses);
    }
    write(accesses, Location::Memory(location), occurrence);
    add_memory_reference(location, ReferenceKind::Write, occurrence, references);
}

fn add_direct_reference(
    memory: &EffectiveAddress,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    kind: ReferenceKind,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let location = memory_location(*memory, size_bytes(memory.size()), at, segment_override);
    let OffsetAddress::Direct(offset) = location.offset else {
        return;
    };
    let target = if kind == ReferenceKind::Address {
        Reference::Offset(offset)
    } else {
        Reference::Memory {
            segment: location.segment,
            offset,
            byte_len: location.byte_len,
        }
    };
    add_reference(
        references,
        StaticReference {
            target,
            kind,
            occurrence: AccessOccurrence::Always,
        },
    );
}

fn add_memory_reference(
    location: MemoryLocation,
    kind: ReferenceKind,
    occurrence: AccessOccurrence,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let OffsetAddress::Direct(offset) = location.offset else {
        return;
    };
    add_reference(
        references,
        StaticReference {
            target: Reference::Memory {
                segment: location.segment,
                offset,
                byte_len: location.byte_len,
            },
            kind,
            occurrence,
        },
    );
}

fn implicit_multiply(
    operand: &Operand,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    if operand_size(operand) == Some(1) {
        read_register8(accesses, Register8::AL, occurrence);
        write_register16(accesses, Register16::AX, occurrence);
    } else {
        read_register16(accesses, Register16::AX, occurrence);
        write_register16(accesses, Register16::AX, occurrence);
        write_register16(accesses, Register16::DX, occurrence);
    }
}

fn implicit_divide(
    operand: &Operand,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_register16(accesses, Register16::AX, occurrence);
    if operand_size(operand) == Some(2) {
        read_register16(accesses, Register16::DX, occurrence);
        write_register16(accesses, Register16::DX, AccessOccurrence::Conditional);
    }
    write_register16(accesses, Register16::AX, AccessOccurrence::Conditional);
}

fn read_jump_target(
    target: &JmpTarget,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match target {
        JmpTarget::IndirectNear(operand) => read_operand(
            operand,
            at,
            segment_override,
            occurrence,
            accesses,
            references,
        ),
        JmpTarget::IndirectFar(memory) => read_memory_width(
            *memory,
            4,
            at,
            segment_override,
            occurrence,
            accesses,
            references,
        ),
        _ => {}
    }
}

fn read_call_target(
    target: &CallTarget,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match target {
        CallTarget::IndirectNear(operand) => read_operand(
            operand,
            at,
            segment_override,
            occurrence,
            accesses,
            references,
        ),
        CallTarget::IndirectFar(memory) => read_memory_width(
            *memory,
            4,
            at,
            segment_override,
            occurrence,
            accesses,
            references,
        ),
        _ => {}
    }
}

fn stack_memory(offset: OffsetAddress, byte_len: u8) -> Location {
    Location::Memory(MemoryLocation {
        segment: SegmentSelection::Register(SegmentRegister::SS),
        offset,
        byte_len,
    })
}

fn frame_memory(displacement: i16, byte_len: u8) -> Location {
    stack_memory(
        OffsetAddress::Effective {
            base: EffectiveAddressBase::Bp,
            displacement,
        },
        byte_len,
    )
}

fn push_stack(
    byte_len: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::SS),
        occurrence,
    );
    read_register16(accesses, Register16::SP, occurrence);
    write_register16(accesses, Register16::SP, occurrence);
    write(
        accesses,
        stack_memory(OffsetAddress::StackRelative(-i16::from(byte_len)), byte_len),
        occurrence,
    );
}

fn pop_stack(
    byte_len: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::SS),
        occurrence,
    );
    read_register16(accesses, Register16::SP, occurrence);
    read(
        accesses,
        stack_memory(OffsetAddress::Stack, byte_len),
        occurrence,
    );
    write_register16(accesses, Register16::SP, occurrence);
}

/// Common V-series vector-zero entry for a known divide error.
///
/// Supply the point saved for resumption, including the physical
/// instruction length. Operand reads and the preceding arithmetic flag
/// changes belong to the triggering instruction. The frame uses those
/// new status bits and the incoming control bits.
pub fn divide_error_entry(resume: AnalysisPoint) -> InstructionSemantics {
    let mut location_accesses = Vec::new();
    let mut static_references = Vec::new();
    exception_accesses(
        SavedPsw::AfterDivide,
        0,
        AccessOccurrence::Always,
        &mut location_accesses,
        &mut static_references,
    );
    InstructionSemantics {
        control_flow: trap_flow(Boundary::DivideError, 0, resume, false),
        location_accesses,
        static_references,
    }
}

enum SavedPsw {
    Incoming,
    OnOverflow,
    AfterDivide,
}

fn save_psw(accesses: &mut Vec<LocationAccess<Location>>, image: SavedPsw, when: AccessOccurrence) {
    use Flag::*;
    if !matches!(image, SavedPsw::AfterDivide) {
        for flag in [Carry, Parity, AuxiliaryCarry, Zero, Sign] {
            read_flag(accesses, flag, when);
        }
        // BRKV has already read V unconditionally to decide entry.
        if matches!(image, SavedPsw::Incoming) {
            read_flag(accesses, Overflow, when);
        }
    }
    for flag in [Trap, InterruptEnable, Direction, Mode] {
        read_flag(accesses, flag, when);
    }
}

fn restore_psw(accesses: &mut Vec<LocationAccess<Location>>, when: AccessOccurrence) {
    // V20/V30 manual POP PSW, RETI. A native routine entered from
    // emulation can restore MD. Otherwise that bit stays set.
    read(accesses, Location::ModeWriteEnable, when);
    write_arithmetic_flags(accesses, when);
    for flag in [Flag::Trap, Flag::InterruptEnable, Flag::Direction] {
        write_flag(accesses, flag, when);
    }
    write_flag(accesses, Flag::Mode, AccessOccurrence::Conditional);
}

fn exception_accesses(
    image: SavedPsw,
    vector: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    interrupt_frame(image, vector, occurrence, accesses, references);
    for flag in [Flag::Trap, Flag::InterruptEnable] {
        write_flag(accesses, flag, occurrence);
    }
}

fn interrupt_frame(
    image: SavedPsw,
    vector: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    save_psw(accesses, image, occurrence);
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::CS),
        occurrence,
    );
    push_stack(6, occurrence, accesses);
    write(
        accesses,
        Location::SegmentRegister(SegmentRegister::CS),
        occurrence,
    );
    let location = MemoryLocation {
        segment: SegmentSelection::Zero,
        offset: OffsetAddress::Direct(u16::from(vector) * 4),
        byte_len: 4,
    };
    read(accesses, Location::Memory(location), occurrence);
    add_memory_reference(location, ReferenceKind::Read, occurrence, references);
}

fn access_port(
    port: PortAddress,
    byte_len: u8,
    kind: AccessKind,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let port = match port {
        PortAddress::Imm8(port) => {
            add_reference(
                references,
                StaticReference {
                    target: Reference::Port { port, byte_len },
                    kind: match kind {
                        AccessKind::Read => ReferenceKind::Read,
                        AccessKind::Write => ReferenceKind::Write,
                    },
                    occurrence,
                },
            );
            PortLocation::Immediate(port)
        }
        PortAddress::Dx => {
            read_register16(accesses, Register16::DX, occurrence);
            PortLocation::DataRegisterDx
        }
    };
    access(
        accesses,
        Location::Port { port, byte_len },
        kind,
        occurrence,
    );
}

fn string_memory(segment: SegmentSelection, index: Register16, byte_len: u8) -> MemoryLocation {
    MemoryLocation {
        segment,
        offset: OffsetAddress::Register(index),
        byte_len,
    }
}

fn string_source_segment(
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
) -> SegmentSelection {
    segment_selection(segment_override.unwrap_or(SegmentRegister::DS), at)
}

fn string_index(
    register: Register16,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_write_register16(accesses, register, occurrence);
    read_flag(accesses, Flag::Direction, occurrence);
}

fn string_input(
    byte_len: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_register16(accesses, Register16::DX, occurrence);
    read(
        accesses,
        Location::Port {
            port: PortLocation::DataRegisterDx,
            byte_len,
        },
        occurrence,
    );
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::ES),
        occurrence,
    );
    write(
        accesses,
        Location::Memory(string_memory(
            SegmentSelection::Register(SegmentRegister::ES),
            Register16::DI,
            byte_len,
        )),
        occurrence,
    );
    string_index(Register16::DI, occurrence, accesses);
}

fn string_output(
    byte_len: u8,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let segment = segment_override.unwrap_or(SegmentRegister::DS);
    read(accesses, Location::SegmentRegister(segment), occurrence);
    read(
        accesses,
        Location::Memory(string_memory(
            string_source_segment(at, segment_override),
            Register16::SI,
            byte_len,
        )),
        occurrence,
    );
    read_register16(accesses, Register16::DX, occurrence);
    write(
        accesses,
        Location::Port {
            port: PortLocation::DataRegisterDx,
            byte_len,
        },
        occurrence,
    );
    string_index(Register16::SI, occurrence, accesses);
}

fn string_move(
    byte_len: u8,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let source_segment = segment_override.unwrap_or(SegmentRegister::DS);
    read(
        accesses,
        Location::SegmentRegister(source_segment),
        occurrence,
    );
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::ES),
        occurrence,
    );
    read(
        accesses,
        Location::Memory(string_memory(
            string_source_segment(at, segment_override),
            Register16::SI,
            byte_len,
        )),
        occurrence,
    );
    write(
        accesses,
        Location::Memory(string_memory(
            SegmentSelection::Register(SegmentRegister::ES),
            Register16::DI,
            byte_len,
        )),
        occurrence,
    );
    string_index(Register16::SI, occurrence, accesses);
    string_index(Register16::DI, occurrence, accesses);
}

fn string_load(
    byte_len: u8,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let segment = segment_override.unwrap_or(SegmentRegister::DS);
    read(accesses, Location::SegmentRegister(segment), occurrence);
    read(
        accesses,
        Location::Memory(string_memory(
            string_source_segment(at, segment_override),
            Register16::SI,
            byte_len,
        )),
        occurrence,
    );
    if byte_len == 1 {
        write_register8(accesses, Register8::AL, occurrence);
    } else {
        write_register16(accesses, Register16::AX, occurrence);
    }
    string_index(Register16::SI, occurrence, accesses);
}

fn string_store(
    byte_len: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    if byte_len == 1 {
        read_register8(accesses, Register8::AL, occurrence);
    } else {
        read_register16(accesses, Register16::AX, occurrence);
    }
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::ES),
        occurrence,
    );
    write(
        accesses,
        Location::Memory(string_memory(
            SegmentSelection::Register(SegmentRegister::ES),
            Register16::DI,
            byte_len,
        )),
        occurrence,
    );
    string_index(Register16::DI, occurrence, accesses);
}

fn string_compare(
    byte_len: u8,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let source_segment = segment_override.unwrap_or(SegmentRegister::DS);
    read(
        accesses,
        Location::SegmentRegister(source_segment),
        occurrence,
    );
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::ES),
        occurrence,
    );
    read(
        accesses,
        Location::Memory(string_memory(
            string_source_segment(at, segment_override),
            Register16::SI,
            byte_len,
        )),
        occurrence,
    );
    read(
        accesses,
        Location::Memory(string_memory(
            SegmentSelection::Register(SegmentRegister::ES),
            Register16::DI,
            byte_len,
        )),
        occurrence,
    );
    string_index(Register16::SI, occurrence, accesses);
    string_index(Register16::DI, occurrence, accesses);
    write_arithmetic_flags(accesses, occurrence);
}

fn string_scan(
    byte_len: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    if byte_len == 1 {
        read_register8(accesses, Register8::AL, occurrence);
    } else {
        read_register16(accesses, Register16::AX, occurrence);
    }
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::ES),
        occurrence,
    );
    read(
        accesses,
        Location::Memory(string_memory(
            SegmentSelection::Register(SegmentRegister::ES),
            Register16::DI,
            byte_len,
        )),
        occurrence,
    );
    string_index(Register16::DI, occurrence, accesses);
    write_arithmetic_flags(accesses, occurrence);
}

// PREPARE can transfer up to 512 bytes. Split only at whole-word
// boundaries, with every region based on the same incoming BP or SP.
fn descending_words(mut words: u16, mut emit: impl FnMut(i16, u8)) {
    let mut displacement = 0;
    while words != 0 {
        let count = words.min(u16::from(u8::MAX / 2));
        let byte_len = (count * 2) as u8;
        displacement -= i16::from(byte_len);
        emit(displacement, byte_len);
        words -= count;
    }
}

fn enter(
    nesting_level: u8,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    // NEC pp. 120–121. Save BP, copy each enclosing pointer, and save
    // the new frame pointer for any nonzero level. Locals reserve space.
    let level = u16::from(nesting_level);
    read_register16(accesses, Register16::BP, occurrence);
    descending_words(level + 1, |disp, len| {
        if disp == -i16::from(len) {
            push_stack(len, occurrence, accesses);
        } else {
            write(
                accesses,
                stack_memory(OffsetAddress::StackRelative(disp), len),
                occurrence,
            );
        }
    });
    descending_words(level.saturating_sub(1), |disp, len| {
        read(accesses, frame_memory(disp, len), occurrence);
    });
    write_register16(accesses, Register16::BP, occurrence);
}

fn external_processor(
    family: ExternalProcessorFamily,
    operation: u8,
    operand: &FloatingPointOperand,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    if let FloatingPointOperand::Memory(memory) = operand {
        address_inputs(*memory, at, segment_override, occurrence, accesses);
    }
    write(
        accesses,
        Location::ExternalProcessorCommand {
            family,
            operation,
            operand: operand.clone(),
        },
        occurrence,
    );
}

// NEC pp. 81–82, 92–93 and Table 2-8, pp. 174–175. EXT reads
// one or two words. INS reads and writes each affected word.
fn bit_field_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    use Instruction::{Ext, ExtImm, Ins, InsImm};
    let (offset, bits) = match *instruction {
        Ins { bit_offset, length } | Ext { bit_offset, length } => {
            read_register8(accesses, length, occurrence);
            (bit_offset, None)
        }
        InsImm { bit_offset, length } | ExtImm { bit_offset, length } => {
            (bit_offset, Some(length.bit_count()))
        }
        _ => unreachable!("expected INS or EXT"),
    };
    let insert = matches!(instruction, Ins { .. } | InsImm { .. });
    let (segment, index, base) = if insert {
        read_register16(accesses, Register16::AX, occurrence);
        (
            SegmentRegister::ES,
            Register16::DI,
            EffectiveAddressBase::Di,
        )
    } else {
        write_register16(accesses, Register16::AX, occurrence);
        (
            segment_override.unwrap_or(SegmentRegister::DS),
            Register16::SI,
            EffectiveAddressBase::Si,
        )
    };
    read_write_register8(accesses, offset, occurrence);
    read_register16(accesses, index, occurrence);
    read(accesses, Location::SegmentRegister(segment), occurrence);
    let word = |offset| {
        Location::Memory(MemoryLocation {
            segment: segment_selection(segment, at),
            offset,
            byte_len: 2,
        })
    };
    let mut transfer = |address, when| {
        read(accesses, word(address), when);
        if insert {
            write(accesses, word(address), when);
        }
    };
    transfer(OffsetAddress::Register(index), occurrence);
    // The next word participates when offset + count > 16. At equality
    // the pointer already advances, but the transfer fits in one word.
    if bits != Some(1) {
        transfer(
            OffsetAddress::Effective {
                base,
                displacement: 2,
            },
            AccessOccurrence::Conditional,
        );
    }
    let advance = if bits == Some(16) {
        occurrence
    } else {
        AccessOccurrence::Conditional
    };
    write_register16(accesses, index, advance);
}

fn packed_bcd_string(
    writes_destination: bool,
    at: AnalysisPoint,
    segment_override: Option<SegmentRegister>,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let source_segment = segment_override.unwrap_or(SegmentRegister::DS);
    read(
        accesses,
        Location::SegmentRegister(source_segment),
        occurrence,
    );
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::ES),
        occurrence,
    );
    let source = Location::Memory(string_memory(
        string_source_segment(at, segment_override),
        Register16::SI,
        1,
    ));
    let destination = Location::Memory(string_memory(
        SegmentSelection::Register(SegmentRegister::ES),
        Register16::DI,
        1,
    ));
    read(accesses, source, occurrence);
    read(accesses, destination.clone(), occurrence);
    if writes_destination {
        write(accesses, destination, occurrence);
    }
    // NEC pp. 15, 157. IX and IY supply the starts of the packed
    // strings. The digit count in CL determines the forward extent.
    for register in [Register16::SI, Register16::DI] {
        read_register16(accesses, register, occurrence);
    }
    read_register8(accesses, Register8::CL, occurrence);
}

fn read_condition(
    accesses: &mut Vec<LocationAccess<Location>>,
    condition: Condition,
    occurrence: AccessOccurrence,
) {
    use Condition::*;
    let flags: &[Flag] = match condition {
        O | No => &[Flag::Overflow],
        B | Nb => &[Flag::Carry],
        E | Ne => &[Flag::Zero],
        Be | A => &[Flag::Carry, Flag::Zero],
        S | Ns => &[Flag::Sign],
        P | Np => &[Flag::Parity],
        L | Ge => &[Flag::Sign, Flag::Overflow],
        Le | G => &[Flag::Zero, Flag::Sign, Flag::Overflow],
        Cxz => {
            read_register16(accesses, Register16::CX, occurrence);
            &[]
        }
    };
    for flag in flags {
        read_flag(accesses, *flag, occurrence);
    }
}

fn write_arithmetic_flags(
    accesses: &mut Vec<LocationAccess<Location>>,
    occurrence: AccessOccurrence,
) {
    for flag in [
        Flag::Carry,
        Flag::Parity,
        Flag::AuxiliaryCarry,
        Flag::Zero,
        Flag::Sign,
        Flag::Overflow,
    ] {
        write_flag(accesses, flag, occurrence);
    }
}

fn write_inc_dec_flags(accesses: &mut Vec<LocationAccess<Location>>, occurrence: AccessOccurrence) {
    for flag in [
        Flag::Parity,
        Flag::AuxiliaryCarry,
        Flag::Zero,
        Flag::Sign,
        Flag::Overflow,
    ] {
        write_flag(accesses, flag, occurrence);
    }
}

fn all_register16() -> [Register16; 8] {
    [
        Register16::AX,
        Register16::CX,
        Register16::DX,
        Register16::BX,
        Register16::SP,
        Register16::BP,
        Register16::SI,
        Register16::DI,
    ]
}

fn read_register8(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: Register8,
    occurrence: AccessOccurrence,
) {
    read(accesses, Location::Register8(register), occurrence);
}

fn write_register8(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: Register8,
    occurrence: AccessOccurrence,
) {
    write(accesses, Location::Register8(register), occurrence);
}

fn read_write_register8(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: Register8,
    occurrence: AccessOccurrence,
) {
    read_register8(accesses, register, occurrence);
    write_register8(accesses, register, occurrence);
}

fn read_register16(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: Register16,
    occurrence: AccessOccurrence,
) {
    read(accesses, Location::Register16(register), occurrence);
}

fn write_register16(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: Register16,
    occurrence: AccessOccurrence,
) {
    write(accesses, Location::Register16(register), occurrence);
}

fn read_write_register16(
    accesses: &mut Vec<LocationAccess<Location>>,
    register: Register16,
    occurrence: AccessOccurrence,
) {
    read_register16(accesses, register, occurrence);
    write_register16(accesses, register, occurrence);
}

fn read_flag(
    accesses: &mut Vec<LocationAccess<Location>>,
    flag: Flag,
    occurrence: AccessOccurrence,
) {
    read(accesses, Location::Flag(flag), occurrence);
}

fn write_flag(
    accesses: &mut Vec<LocationAccess<Location>>,
    flag: Flag,
    occurrence: AccessOccurrence,
) {
    write(accesses, Location::Flag(flag), occurrence);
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

fn advance(location: CodeLocation, byte_len: usize) -> CodeLocation {
    CodeLocation {
        seg: location.seg,
        off: location.off.wrapping_add(byte_len as u16),
    }
}

fn relative_target(next: CodeLocation, displacement: i32) -> CodeLocation {
    CodeLocation {
        seg: next.seg,
        off: (i32::from(next.off) + displacement) as u16,
    }
}

pub(crate) fn storage_relation(left: &Location, right: &Location) -> StorageRelation {
    use StorageRelation::*;
    if left == right {
        return Same;
    }
    match (left, right) {
        (Location::Register16(word), Location::Register8(byte))
        | (Location::Register8(byte), Location::Register16(word))
            if byte.parent() == *word =>
        {
            Overlapping
        }
        (Location::Register8(left), Location::Register8(right))
            if left.parent() == right.parent() =>
        {
            Disjoint
        }
        (Location::Flags, Location::Flag(_)) | (Location::Flag(_), Location::Flags) => Overlapping,
        (Location::Memory(left), Location::Memory(right)) => memory_relation(*left, *right),
        // A runtime address can alias other memory, never an internal
        // register, PSW field, or a port in the separate I/O space.
        (Location::Memory(_), _) | (_, Location::Memory(_)) => Disjoint,
        (
            Location::Port {
                port: PortLocation::Immediate(left),
                byte_len: left_len,
            },
            Location::Port {
                port: PortLocation::Immediate(right),
                byte_len: right_len,
            },
        ) => range_relation(u16::from(*left), *left_len, u16::from(*right), *right_len),
        (Location::Port { .. }, Location::Port { .. }) => Unknown,
        _ => Disjoint,
    }
}

fn memory_relation(left: MemoryLocation, right: MemoryLocation) -> StorageRelation {
    if left.segment != right.segment {
        return StorageRelation::Unknown;
    }
    let stack = |offset| match offset {
        OffsetAddress::Stack => Some(0),
        OffsetAddress::StackRelative(d) => Some(d as u16),
        _ => None,
    };
    let (a, b) = match (left.offset, right.offset) {
        (OffsetAddress::Direct(a), OffsetAddress::Direct(b)) => (a, b),
        (a, b) => {
            let (Some(a), Some(b)) = (stack(a), stack(b)) else {
                return StorageRelation::Unknown;
            };
            (a, b)
        }
    };
    if a == b && left.byte_len == right.byte_len {
        return StorageRelation::Same;
    }
    range_relation(a, left.byte_len, b, right.byte_len)
}

fn range_relation(left: u16, left_len: u8, right: u16, right_len: u8) -> StorageRelation {
    // Equal locations were already handled. Two remaining nonempty ranges
    // overlap if either starts inside the other in this 16-bit space.
    if left.wrapping_sub(right) < u16::from(right_len)
        || right.wrapping_sub(left) < u16::from(left_len)
    {
        StorageRelation::Overlapping
    } else {
        StorageRelation::Disjoint
    }
}
