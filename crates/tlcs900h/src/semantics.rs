//! Complete static meaning for the TLCS-900/H instruction profile.

#[cfg(kani)]
mod effects;
mod stack;

use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, ControlTarget, LocationAccess,
    ReferenceKind, StaticReference, StorageRelation,
};

use crate::{
    ArithmeticOperation, BitOperation, Condition, CurrentRegister, DestinationMemoryInstruction,
    DestinationMemoryOperation, EncodeError, GeneralRegister, Instruction, MainInstruction,
    MemoryAddress as OperandAddress, OperandSize, RegisterEncoding, RegisterInstruction,
    RegisterOperation, ShiftOperation, SourceMemoryInstruction, SourceMemoryOperation,
};

/// Statically known context at one TLCS-900/H instruction address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnalysisPoint {
    /// 24-bit architectural program address.
    pub location: crate::CodeLocation,
    /// Current register-file bank when known by the analysis.
    pub current_bank: CurrentBank,
}

impl AnalysisPoint {
    /// Constructs a placed instruction with an unknown current register bank.
    pub const fn new(location: crate::CodeLocation) -> Self {
        Self {
            location: location & 0x00ff_ffff,
            current_bank: CurrentBank::Unknown,
        }
    }

    /// Takes the two variable RFP bits. The 900/H fixes RFP2 at zero.
    pub const fn with_current_bank(location: crate::CodeLocation, bank: u8) -> Self {
        Self {
            location: location & 0x00ff_ffff,
            current_bank: CurrentBank::Known(bank & 3),
        }
    }
}

/// Current-register bank selected by the register-file pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CurrentBank {
    /// Statically known bank number, from zero through three.
    Known(u8),
    /// Bank cannot be recovered statically.
    Unknown,
}

/// Runtime-derived TLCS-900/H control destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndirectTarget {
    /// Legacy representation. JP and CALL with a 16-bit address produce direct targets.
    ProgramBankOffset(u16),
    /// Target formed from an effective-address operand.
    EffectiveAddress(OperandAddress),
    /// Return address loaded from the system stack.
    StackReturn,
    /// Return address and status loaded from an interrupt frame.
    InterruptFrame,
    /// Handler selected by a software-interrupt vector.
    SoftwareInterruptVector(u8),
}

/// Synchronous TLCS-900/H execution boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// HALT waits for an accepted interrupt or reset.
    Halt,
    /// Software interrupt selected by the embedded vector number.
    SoftwareInterrupt(u8),
}

/// Explicit register storage selected by an operand prefix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RegisterLocation {
    /// Register in the current bank selected by the register-file pointer.
    Current {
        /// Current-bank knowledge at the instruction point.
        bank: CurrentBank,
        /// Size-specific current-register selector.
        register: CurrentRegister,
        /// Access width.
        size: OperandSize,
    },
    /// Extended register-map byte range.
    Extended {
        /// First register-map byte code.
        register: GeneralRegister,
        /// Access width.
        size: OperandSize,
    },
}

/// Stable implicit architectural state used by instruction families.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImplicitState {
    /// System stack pointer XSP. Stack accesses also name the memory transferred.
    StackPointer,
    /// Primary accumulator used by dedicated accumulator forms.
    Accumulator,
    /// Register-file pointer selecting current-register storage.
    RegisterFilePointer,
    /// Interrupt-priority mask.
    InterruptMask,
    /// Legacy block source. Accesses name the selected long register.
    StringSource,
    /// Legacy block destination. Copies name XDE or XIX.
    StringDestination,
    /// Legacy block counter. Accesses name BC.
    StringCounter,
    /// Legacy accumulator location. MULA names its encoded long register directly.
    MultiplyAccumulator,
}

/// TLCS-900/H architectural storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// Explicit current or extended register storage.
    Register(RegisterLocation),
    /// Whole status register.
    Status,
    /// Active F byte, including all six live flags.
    Flags,
    /// Alternate F' byte used by EX F,F'. Separate from SR.
    AlternateFlags,
    /// S, the sign flag.
    SignFlag,
    /// Z, the zero flag.
    ZeroFlag,
    /// H, the half-carry flag.
    HalfCarryFlag,
    /// V, shared between parity and overflow.
    ParityOverflowFlag,
    /// N, the add/subtract flag.
    SubtractFlag,
    /// Carry flag addressed independently by carry instructions.
    CarryFlag,
    /// Byte view at a control-register selector.
    ControlRegister(u8),
    /// Word view starting at a control-register selector.
    ControlRegisterWord(u8),
    /// Longword view starting at a control-register selector.
    ControlRegisterLong(u8),
    /// Stable implicit state used by an instruction family.
    Implicit(ImplicitState),
    /// Symbolic memory storage.
    Memory(MemoryLocation),
}

impl Location {
    /// True for one of the six independently addressable bits of F.
    pub const fn is_flag_bit(self) -> bool {
        matches!(
            self,
            Self::SignFlag
                | Self::ZeroFlag
                | Self::HalfCarryFlag
                | Self::ParityOverflowFlag
                | Self::SubtractFlag
                | Self::CarryFlag
        )
    }
}
/// One symbolic TLCS-900/H memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemoryLocation {
    /// Typed effective-address rule.
    pub address: EffectiveAddress,
    /// Access width in bytes.
    pub byte_len: u8,
}

/// Address source of a semantic memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EffectiveAddress {
    /// Address explicitly encoded by an instruction operand.
    Operand(OperandAddress),
    /// System-stack read beginning at the incoming XSP.
    Stack,
    /// System-stack write below the incoming XSP by the access width.
    StackPush,
    /// The stack operation and the explicit address both update XSP.
    /// Some holds the explicit address and None names the implicit stack
    /// access. Their ordering is outside this profile.
    StackWithUpdate(Option<OperandAddress>),
    /// Four-byte vector entry at the product's vector base plus four times the number.
    SoftwareInterruptVector(u8),
    /// Legacy block destination. Copies use the corresponding current indirect operand.
    StringDestination,
}

/// Statically resolved TLCS-900/H address reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Contiguous logical byte range. A transfer wrapping past
    /// $ffffff contributes a second range beginning at zero.
    Memory {
        /// First referenced byte.
        address: u32,
        /// Referenced byte count.
        byte_len: u8,
    },
    /// Address produced or used without claiming a memory read.
    Address(u32),
}

/// Failure to form sound TLCS-900/H static facts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SemanticError {
    /// An untaken JP or CALL may still update its address register.
    /// The raw encoding is valid, but the profile cannot decide this effect.
    #[error("unresolved address update on an untaken JP or CALL (condition {condition:?})")]
    UnresolvedBranchUpdate {
        /// Transfer predicate, including the always-false condition.
        condition: Condition,
    },
    /// The four-bit selector does not name a bit of the byte operand.
    #[error("{operation:?} has no defined byte result for bit {bit}")]
    UnsupportedByteBit {
        /// Operation selecting the bit.
        operation: BitOperation,
        /// Encoded bit number in 8..=15.
        bit: u8,
    },
    /// The typed instruction is not encodable in the exact profile.
    #[error(transparent)]
    Encode(#[from] EncodeError),
}

/// Shared control-flow result specialized with TLCS-900/H vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<AnalysisPoint, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with TLCS-900/H vocabulary.
pub type InstructionSemantics = typed_isa_core::InstructionSemantics<
    AnalysisPoint,
    IndirectTarget,
    Boundary,
    Location,
    Reference,
>;

// The codec admits these operands. Only publish facts if the profile
// can account for the effects on every path.
fn check_effects(instruction: &Instruction) -> Result<(), SemanticError> {
    use DestinationMemoryInstruction::{Call, Jump};
    // CPU900H-17/18, -43/44, -57 and -85 specify the address update
    // and the transfer separately. A missed transfer does not push a
    // return address, but it is unclear whether it updates the pointer.
    if let Instruction::DestinationMemory(DestinationMemoryOperation {
        destination: OperandAddress::PreDecrement { .. } | OperandAddress::PostIncrement { .. },
        instruction: Jump(condition) | Call(condition),
    }) = *instruction
        && condition != Condition::True
    {
        return Err(SemanticError::UnresolvedBranchUpdate { condition });
    }
    // The #4 field is valid for both sizes (CPU900H-163). The notes
    // for the carry operations distinguish an undefined result from
    // STCF's unchanged byte. Do not wrap the index modulo eight or
    // infer a result for other operations outside the target width.
    if let Instruction::Register(RegisterOperation {
        size: OperandSize::Byte,
        instruction:
            RegisterInstruction::CarryImmediate { operation, bit }
            | RegisterInstruction::BitImmediate { operation, bit },
        ..
    }) = *instruction
        && bit >= 8
        && operation != BitOperation::StoreCarry
    {
        return Err(SemanticError::UnsupportedByteBit { operation, bit });
    }
    Ok(())
}

pub(crate) fn semantics(
    instruction: &Instruction,
    at: AnalysisPoint,
) -> Result<InstructionSemantics, SemanticError> {
    let bytes = crate::codec::encoded_bytes(instruction)?;
    check_effects(instruction)?;
    let next = AnalysisPoint {
        location: at.location.wrapping_add(bytes.len() as u32) & 0x00ff_ffff,
        current_bank: successor_bank(instruction, at.current_bank),
    };
    let mut accesses = Vec::new();
    instruction_accesses(instruction, at, &mut accesses);
    stack::simultaneous(instruction, &mut accesses);
    Ok(InstructionSemantics {
        control_flow: control_flow(instruction, at, next),
        static_references: static_references(instruction, at, &accesses),
        location_accesses: accesses,
    })
}

fn successor_bank(instruction: &Instruction, bank: CurrentBank) -> CurrentBank {
    use CurrentBank::{Known, Unknown};
    use MainInstruction as M;
    // CPU900H-10. INCF and DECF discard the carry or borrow.
    match (instruction, bank) {
        (Instruction::Main(M::LoadRegisterFilePointer(n)), _) => Known(*n),
        (Instruction::Main(M::IncrementRegisterFilePointer), Known(n)) => {
            Known(n.wrapping_add(1) & 3)
        }
        (Instruction::Main(M::DecrementRegisterFilePointer), Known(n)) => {
            Known(n.wrapping_sub(1) & 3)
        }
        (Instruction::Main(M::PopStatus), _) => Unknown,
        _ => bank,
    }
}

fn control_flow(instruction: &Instruction, at: AnalysisPoint, next: AnalysisPoint) -> ControlFlow {
    use MainInstruction as M;
    match *instruction {
        Instruction::Main(M::Halt) => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Wait {
                kind: Boundary::Halt,
                resume: next,
            }),
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Main(M::Return | M::ReturnAndDeallocate(_)) => return_flow(None),
        Instruction::Main(M::ReturnFromInterrupt) => ControlFlow {
            action: ControlAction::ExceptionReturn {
                target: IndirectTarget::InterruptFrame,
            },
            fallthrough: None,
            delay_slot: None,
        },
        // CPU900H-21 and -166. PC receives the absolute value of #16.
        Instruction::Main(M::JumpDirect16(target)) => transfer(
            ControlTarget::Direct(AnalysisPoint {
                location: u32::from(target),
                ..at
            }),
            None,
        ),
        Instruction::Main(M::JumpDirect24(target)) => transfer(
            ControlTarget::Direct(AnalysisPoint {
                location: target & 0x00ff_ffff,
                ..at
            }),
            None,
        ),
        Instruction::Main(M::CallDirect16(target)) => linked_transfer(
            ControlTarget::Direct(AnalysisPoint {
                location: u32::from(target),
                ..at
            }),
            next,
            None,
        ),
        Instruction::Main(M::CallDirect24(target)) => linked_transfer(
            ControlTarget::Direct(AnalysisPoint {
                location: target & 0x00ff_ffff,
                ..at
            }),
            next,
            None,
        ),
        Instruction::Main(M::CallRelative(displacement)) => linked_transfer(
            ControlTarget::Direct(relative(next, i32::from(displacement))),
            next,
            None,
        ),
        Instruction::Main(M::JumpRelative {
            condition,
            displacement,
        }) => conditional_transfer(condition, relative(next, i32::from(displacement)), next),
        Instruction::Main(M::JumpRelativeLong {
            condition,
            displacement,
        }) => conditional_transfer(condition, relative(next, i32::from(displacement)), next),
        Instruction::Main(M::SoftwareInterrupt(vector)) => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Trap {
                kind: Boundary::SoftwareInterrupt(vector),
                target: Some(ControlTarget::Indirect(
                    IndirectTarget::SoftwareInterruptVector(vector),
                )),
                resume: Some(next),
            }),
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Register(RegisterOperation {
            instruction: RegisterInstruction::DecrementJump(displacement),
            ..
        }) => ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(relative(next, i32::from(displacement))),
            },
            fallthrough: Some(next),
            delay_slot: None,
        },
        Instruction::DestinationMemory(DestinationMemoryOperation {
            destination,
            instruction: DestinationMemoryInstruction::Jump(condition),
        }) => conditional_indirect_transfer(condition, destination, next, false),
        Instruction::DestinationMemory(DestinationMemoryOperation {
            destination,
            instruction: DestinationMemoryInstruction::Call(condition),
        }) => conditional_indirect_transfer(condition, destination, next, true),
        Instruction::DestinationMemory(DestinationMemoryOperation {
            instruction: DestinationMemoryInstruction::Return(condition),
            ..
        }) if condition != Condition::False => return_flow(condition_fallthrough(condition, next)),
        _ => ControlFlow {
            action: ControlAction::Continue,
            fallthrough: Some(next),
            delay_slot: None,
        },
    }
}

fn transfer(
    target: ControlTarget<AnalysisPoint, IndirectTarget>,
    fallthrough: Option<AnalysisPoint>,
) -> ControlFlow {
    ControlFlow {
        action: ControlAction::Transfer { target },
        fallthrough,
        delay_slot: None,
    }
}

fn linked_transfer(
    target: ControlTarget<AnalysisPoint, IndirectTarget>,
    return_site: AnalysisPoint,
    fallthrough: Option<AnalysisPoint>,
) -> ControlFlow {
    ControlFlow {
        action: ControlAction::LinkedTransfer {
            target,
            return_site,
        },
        fallthrough,
        delay_slot: None,
    }
}

fn return_flow(fallthrough: Option<AnalysisPoint>) -> ControlFlow {
    ControlFlow {
        action: ControlAction::Return {
            target: IndirectTarget::StackReturn,
        },
        fallthrough,
        delay_slot: None,
    }
}

fn conditional_transfer(
    condition: Condition,
    target: AnalysisPoint,
    next: AnalysisPoint,
) -> ControlFlow {
    match condition {
        Condition::False => ControlFlow {
            action: ControlAction::Continue,
            fallthrough: Some(next),
            delay_slot: None,
        },
        Condition::True => transfer(ControlTarget::Direct(target), None),
        _ => transfer(ControlTarget::Direct(target), Some(next)),
    }
}

fn conditional_indirect_transfer(
    condition: Condition,
    address: OperandAddress,
    next: AnalysisPoint,
    link: bool,
) -> ControlFlow {
    if condition == Condition::False {
        return ControlFlow {
            action: ControlAction::Continue,
            fallthrough: Some(next),
            delay_slot: None,
        };
    }
    let target = direct_address(address)
        .map(|location| ControlTarget::Direct(AnalysisPoint { location, ..next }))
        .unwrap_or(ControlTarget::Indirect(IndirectTarget::EffectiveAddress(
            address,
        )));
    let fallthrough = condition_fallthrough(condition, next);
    if link {
        linked_transfer(target, next, fallthrough)
    } else {
        transfer(target, fallthrough)
    }
}

fn condition_fallthrough(condition: Condition, next: AnalysisPoint) -> Option<AnalysisPoint> {
    (condition != Condition::True).then_some(next)
}

fn relative(base: AnalysisPoint, displacement: i32) -> AnalysisPoint {
    AnalysisPoint {
        location: base.location.wrapping_add_signed(displacement) & 0x00ff_ffff,
        ..base
    }
}

fn instruction_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    match *instruction {
        Instruction::Main(main) => main_accesses(main, at, accesses),
        Instruction::Register(operation) => register_accesses(operation, at, accesses),
        Instruction::SourceMemory(operation) => source_memory_accesses(operation, at, accesses),
        Instruction::DestinationMemory(operation) => {
            destination_memory_accesses(operation, at, accesses)
        }
    }
}

fn main_accesses(
    instruction: MainInstruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    use MainInstruction::*;
    match instruction {
        Nop | Halt | JumpDirect16(_) | JumpDirect24(_) => {}
        PushStatus => {
            read(accesses, Location::Status, AccessOccurrence::Always);
            stack_write(accesses, 2);
        }
        PopStatus => {
            stack_read(accesses, 2);
            write(accesses, Location::Status, AccessOccurrence::Always);
        }
        EnableInterrupt(_) | DisableInterrupt => write(
            accesses,
            Location::Implicit(ImplicitState::InterruptMask),
            AccessOccurrence::Always,
        ),
        ReturnFromInterrupt => {
            stack_read(accesses, 6);
            write(accesses, Location::Status, AccessOccurrence::Always);
            // CPU900H-129. RETI also decrements INTNEST.
            read_write(accesses, INTNEST);
        }
        LoadDirect8Byte { address, .. } => memory_write(
            accesses,
            OperandAddress::Direct8(address),
            1,
            AccessOccurrence::Always,
        ),
        PushImmediateByte(_) => stack_write(accesses, 1),
        LoadDirect8Word { address, .. } => memory_write(
            accesses,
            OperandAddress::Direct8(address),
            2,
            AccessOccurrence::Always,
        ),
        PushImmediateWord(_) => stack_write(accesses, 2),
        IncrementRegisterFilePointer | DecrementRegisterFilePointer => {
            read_write_implicit(accesses, ImplicitState::RegisterFilePointer)
        }
        LoadRegisterFilePointer(_) => write(
            accesses,
            Location::Implicit(ImplicitState::RegisterFilePointer),
            AccessOccurrence::Always,
        ),
        Return => stack_read(accesses, 4),
        ReturnAndDeallocate(_) => {
            stack_read(accesses, 4);
            read_write_implicit(accesses, ImplicitState::StackPointer);
        }
        ResetCarry | SetCarry | ComplementCarry | ZeroToCarry => {
            // CPU900H-163 and the flag diagram on p. 125 agree on H/N/C.
            // CCF and ZCF give H an undefined value (a clobber).
            use Location::{CarryFlag, HalfCarryFlag, SubtractFlag, ZeroFlag};
            if instruction == ComplementCarry {
                read(accesses, CarryFlag, AccessOccurrence::Always);
            } else if instruction == ZeroToCarry {
                read(accesses, ZeroFlag, AccessOccurrence::Always);
            }
            write_flags(accesses, &[HalfCarryFlag, SubtractFlag, CarryFlag]);
        }
        PushAccumulator => {
            read(accesses, accumulator(at), AccessOccurrence::Always);
            stack_write(accesses, 1);
        }
        PopAccumulator => {
            stack_read(accesses, 1);
            write(accesses, accumulator(at), AccessOccurrence::Always);
        }
        ExchangeFlags => {
            read_write(accesses, Location::Flags);
            read_write(accesses, Location::AlternateFlags);
        }
        PushFlags => {
            read(accesses, Location::Flags, AccessOccurrence::Always);
            stack_write(accesses, 1);
        }
        PopFlags => {
            stack_read(accesses, 1);
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
        CallDirect16(_) | CallDirect24(_) | CallRelative(_) => stack_write(accesses, 4),
        LoadCurrentImmediate {
            destination, size, ..
        } => write_current(accesses, at, destination, size, AccessOccurrence::Always),
        PushCurrent { source, size } => {
            read_current(accesses, at, source, size, AccessOccurrence::Always);
            stack_write(accesses, size.byte_len() as u8);
        }
        PopCurrent { destination, size } => {
            stack_read(accesses, size.byte_len() as u8);
            write_current(accesses, at, destination, size, AccessOccurrence::Always);
        }
        JumpRelative { condition, .. } | JumpRelativeLong { condition, .. } => {
            read_condition(accesses, condition)
        }
        LoadExtract { address, .. } => memory_write(
            accesses,
            OperandAddress::Direct8(address),
            1,
            AccessOccurrence::Always,
        ),
        SoftwareInterrupt(vector) => {
            // CPU900H-148 and TMP95C061B §3.3.1, steps 2, 4 and 5.
            // A software interrupt saves SR without changing IFF.
            read(accesses, Location::Status, AccessOccurrence::Always);
            stack_write(accesses, 6);
            read_write(accesses, INTNEST);
            read(
                accesses,
                Location::Memory(MemoryLocation {
                    address: EffectiveAddress::SoftwareInterruptVector(vector),
                    byte_len: 4,
                }),
                AccessOccurrence::Always,
            );
        }
    }
}

fn register_accesses(
    operation: RegisterOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    use RegisterInstruction::*;
    let target = register_location(at, operation.register, operation.size);
    match operation.instruction {
        LoadImmediate(_) | LoadSmallImmediate(_) => {
            write(accesses, target, AccessOccurrence::Always)
        }
        SetCondition(condition) => {
            read_condition(accesses, condition);
            write(accesses, target, AccessOccurrence::Always);
        }
        Push => {
            read(accesses, target, AccessOccurrence::Always);
            stack_write(accesses, operation.size.byte_len() as u8);
        }
        Pop => {
            stack_read(accesses, operation.size.byte_len() as u8);
            write(accesses, target, AccessOccurrence::Always);
        }
        Complement => {
            read_write(accesses, target);
            write_flags(accesses, &[Location::HalfCarryFlag, Location::SubtractFlag]);
        }
        Negate => {
            read_write(accesses, target);
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
        DecimalAdjust => {
            // CPU900H-68/69. The correction depends on C, H and N. N survives.
            use Location::{
                CarryFlag, HalfCarryFlag, ParityOverflowFlag, SignFlag, SubtractFlag, ZeroFlag,
            };
            for input in [CarryFlag, HalfCarryFlag, SubtractFlag] {
                read(accesses, input, AccessOccurrence::Always);
            }
            read_write(accesses, target);
            write_flags(
                accesses,
                &[
                    SignFlag,
                    ZeroFlag,
                    HalfCarryFlag,
                    ParityOverflowFlag,
                    CarryFlag,
                ],
            );
        }
        ExtendZero
        | ExtendSign
        | Mirror
        | DecrementJump(_)
        | ModuloIncrement { .. }
        | ModuloDecrement { .. } => read_write(accesses, target),
        PointerAdjust => {
            // CPU900H-118. An even pointer is left alone.
            read(accesses, target, AccessOccurrence::Always);
            write(accesses, target, AccessOccurrence::Conditional);
        }
        Increment(_) | Decrement(_) => {
            read_write(accesses, target);
            if operation.size == OperandSize::Byte {
                write_flags(accesses, NON_CARRY);
            }
        }
        MultiplyImmediate { .. } | DivideImmediate { .. } => multiply_divide(
            accesses,
            at,
            operation.register,
            operation.size,
            matches!(operation.instruction, DivideImmediate { .. }),
        ),
        Link(_) => {
            read_write(accesses, target);
            stack_write(accesses, 4);
        }
        Unlink => {
            // UNLK restores XSP from the frame register before the pop.
            let frame = match operation.register {
                RegisterEncoding::Current(reg) => OperandAddress::CurrentIndirect(reg),
                RegisterEncoding::Extended(reg) => OperandAddress::Register(reg),
            };
            read_write(accesses, target);
            memory_read(accesses, frame, 4, AccessOccurrence::Always);
            write(
                accesses,
                Location::Implicit(ImplicitState::StackPointer),
                AccessOccurrence::Always,
            );
        }
        BitSearchForward | BitSearchBackward => {
            read(accesses, target, AccessOccurrence::Always);
            write(accesses, accumulator(at), AccessOccurrence::Always);
            write(
                accesses,
                Location::ParityOverflowFlag,
                AccessOccurrence::Always,
            );
        }
        MultiplyAccumulate => {
            // CPU900H-110. The word prefix describes the two factors.
            // The selected register accumulates their product as a longword.
            let xde = CurrentRegister::from_index(2);
            let xhl = CurrentRegister::from_index(3);
            for pointer in [xde, xhl] {
                read_current(
                    accesses,
                    at,
                    pointer,
                    OperandSize::Long,
                    AccessOccurrence::Always,
                );
                memory_read(
                    accesses,
                    OperandAddress::CurrentIndirect(pointer),
                    2,
                    AccessOccurrence::Always,
                );
            }
            write_current(
                accesses,
                at,
                xhl,
                OperandSize::Long,
                AccessOccurrence::Always,
            );
            read_write(
                accesses,
                register_location(at, operation.register, OperandSize::Long),
            );
            write_flags(
                accesses,
                &[
                    Location::SignFlag,
                    Location::ZeroFlag,
                    Location::ParityOverflowFlag,
                ],
            );
        }
        // CPU900H-145. A known out-of-byte STCF leaves the register
        // untouched. An accumulator index can select either outcome.
        CarryImmediate {
            operation: BitOperation::StoreCarry,
            bit,
        } if operation.size == OperandSize::Byte && bit >= 8 => {}
        CarryImmediate { operation, .. } | BitImmediate { operation, .. } => {
            bit_operation(accesses, target, operation, AccessOccurrence::Always)
        }
        CarryAccumulator(bit_op) => {
            read(accesses, accumulator(at), AccessOccurrence::Always);
            let store = if operation.size == OperandSize::Byte {
                AccessOccurrence::Conditional
            } else {
                AccessOccurrence::Always
            };
            bit_operation(accesses, target, bit_op, store);
        }
        LoadControl { control_code } => {
            read(accesses, target, AccessOccurrence::Always);
            write(
                accesses,
                control_location(control_code, operation.size),
                AccessOccurrence::Always,
            );
        }
        StoreControl { control_code } => {
            read(
                accesses,
                control_location(control_code, operation.size),
                AccessOccurrence::Always,
            );
            write(accesses, target, AccessOccurrence::Always);
        }
        MultiplyCurrent { source: pair, .. } | DivideCurrent { source: pair, .. } => {
            read(accesses, target, AccessOccurrence::Always);
            multiply_divide(
                accesses,
                at,
                RegisterEncoding::Current(pair),
                operation.size,
                matches!(operation.instruction, DivideCurrent { .. }),
            );
        }
        ArithmeticCurrent {
            operation: arithmetic,
            other,
        } => {
            arithmetic_inputs(accesses, arithmetic);
            // CPU900H-160, -162. The prefix names r, the opcode names R.
            read(accesses, target, AccessOccurrence::Always);
            let destination = current_location(at, other, operation.size);
            read(accesses, destination, AccessOccurrence::Always);
            if arithmetic != ArithmeticOperation::Compare {
                write(accesses, destination, AccessOccurrence::Always);
            }
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
        LoadFromCurrent(source) => {
            read_current(
                accesses,
                at,
                source,
                operation.size,
                AccessOccurrence::Always,
            );
            write(accesses, target, AccessOccurrence::Always);
        }
        LoadToCurrent(destination) => {
            read(accesses, target, AccessOccurrence::Always);
            write_current(
                accesses,
                at,
                destination,
                operation.size,
                AccessOccurrence::Always,
            );
        }
        ExchangeCurrent(other) => {
            read_write(accesses, target);
            read_write(accesses, current_location(at, other, operation.size));
        }
        ArithmeticImmediate {
            operation: arithmetic,
            ..
        } => {
            arithmetic_inputs(accesses, arithmetic);
            if arithmetic == ArithmeticOperation::Compare {
                read(accesses, target, AccessOccurrence::Always);
            } else {
                read_write(accesses, target);
            }
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
        CompareSmallImmediate(_) => {
            read(accesses, target, AccessOccurrence::Always);
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
        ShiftImmediate {
            operation: shift, ..
        }
        | ShiftAccumulator(shift) => {
            if matches!(operation.instruction, ShiftAccumulator(_)) {
                read(accesses, accumulator(at), AccessOccurrence::Always);
            }
            shift_inputs(accesses, shift);
            read_write(accesses, target);
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
    }
}

// CPU900H-74, -109. For a byte operation, compact codes 1/3/5/7
// name A/C/E/L as the low half of WA/BC/DE/HL. Extended codes already
// name the first byte of the result. The codec checks size and alignment.
fn multiply_divide(
    accesses: &mut Vec<LocationAccess<Location>>,
    at: AnalysisPoint,
    selector: RegisterEncoding,
    size: OperandSize,
    divide: bool,
) {
    let (pair, width) = match size {
        OperandSize::Byte => {
            let pair = match selector {
                RegisterEncoding::Current(r) => {
                    RegisterEncoding::Current(CurrentRegister::from_index(r.index() / 2))
                }
                RegisterEncoding::Extended(_) => selector,
            };
            (pair, OperandSize::Word)
        }
        OperandSize::Word => (selector, OperandSize::Long),
        OperandSize::Long => unreachable!("no long multiply or divide source"),
    };
    let result = register_location(at, pair, width);
    if divide {
        read_write(accesses, result);
        write(
            accesses,
            Location::ParityOverflowFlag,
            AccessOccurrence::Always,
        );
    } else {
        read(
            accesses,
            register_location(at, selector, size),
            AccessOccurrence::Always,
        );
        write(accesses, result, AccessOccurrence::Always);
    }
}

fn source_memory_accesses(
    operation: SourceMemoryOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    use SourceMemoryInstruction::*;
    let width = operation.size.byte_len() as u8;
    address_inputs(accesses, at, operation.source, AccessOccurrence::Always);
    let memory = Location::Memory(MemoryLocation {
        address: EffectiveAddress::Operand(operation.source),
        byte_len: width,
    });
    match operation.instruction {
        Push => {
            read(accesses, memory, AccessOccurrence::Always);
            stack_write(accesses, width);
        }
        RotateLeftDigit | RotateRightDigit => {
            read_write(accesses, memory);
            read_write(accesses, accumulator(at));
            write_flags(accesses, NON_CARRY);
        }
        LoadIncrement
        | LoadIncrementRepeat
        | LoadDecrement
        | LoadDecrementRepeat
        | CompareIncrement
        | CompareIncrementRepeat
        | CompareDecrement
        | CompareDecrementRepeat => {
            read(accesses, memory, AccessOccurrence::Always);
            // CPU900H-159. All eight forms step their source and decrement BC.
            let OperandAddress::CurrentIndirect(source) = operation.source else {
                unreachable!("block instructions require a current pointer")
            };
            write_current(
                accesses,
                at,
                source,
                OperandSize::Long,
                AccessOccurrence::Always,
            );
            read_write(
                accesses,
                current_location(at, CurrentRegister::from_index(1), OperandSize::Word),
            );
            if matches!(
                operation.instruction,
                CompareIncrement
                    | CompareIncrementRepeat
                    | CompareDecrement
                    | CompareDecrementRepeat
            ) {
                write_flags(accesses, NON_CARRY);
                let accumulator = if operation.size == OperandSize::Byte {
                    accumulator(at)
                } else {
                    current_location(at, CurrentRegister::from_index(0), OperandSize::Word)
                };
                read(accesses, accumulator, AccessOccurrence::Always);
            } else {
                write_flags(
                    accesses,
                    &[
                        Location::HalfCarryFlag,
                        Location::ParityOverflowFlag,
                        Location::SubtractFlag,
                    ],
                );
                let destination = match source.index() {
                    3 => CurrentRegister::from_index(2), // XHL to XDE
                    5 => CurrentRegister::from_index(4), // XIY to XIX
                    _ => unreachable!("invalid block transfer pair"),
                };
                read_write(
                    accesses,
                    current_location(at, destination, OperandSize::Long),
                );
                memory_write(
                    accesses,
                    OperandAddress::CurrentIndirect(destination),
                    width,
                    AccessOccurrence::Always,
                );
            }
        }
        LoadToDirect16(address) => {
            read(accesses, memory, AccessOccurrence::Always);
            memory_write(
                accesses,
                OperandAddress::Direct16(address),
                width,
                AccessOccurrence::Always,
            );
        }
        LoadToCurrent(destination) => {
            read(accesses, memory, AccessOccurrence::Always);
            write_current(
                accesses,
                at,
                destination,
                operation.size,
                AccessOccurrence::Always,
            );
        }
        ExchangeCurrent(register) => {
            read_write(accesses, memory);
            read_write(accesses, current_location(at, register, operation.size));
        }
        ArithmeticImmediate {
            operation: arithmetic,
            ..
        } => {
            arithmetic_inputs(accesses, arithmetic);
            if arithmetic == ArithmeticOperation::Compare {
                read(accesses, memory, AccessOccurrence::Always);
            } else {
                read_write(accesses, memory);
            }
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
        MultiplyCurrent { destination, .. } | DivideCurrent { destination, .. } => {
            read(accesses, memory, AccessOccurrence::Always);
            multiply_divide(
                accesses,
                at,
                RegisterEncoding::Current(destination),
                operation.size,
                matches!(operation.instruction, DivideCurrent { .. }),
            );
        }
        Increment(_) | Decrement(_) => {
            read_write(accesses, memory);
            write_flags(accesses, NON_CARRY);
        }
        Shift(shift) => {
            shift_inputs(accesses, shift);
            read_write(accesses, memory);
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
        ArithmeticCurrent {
            operation: arithmetic,
            current,
            destination_is_memory,
        } => {
            arithmetic_inputs(accesses, arithmetic);
            read_current(
                accesses,
                at,
                current,
                operation.size,
                AccessOccurrence::Always,
            );
            if destination_is_memory && arithmetic != ArithmeticOperation::Compare {
                read_write(accesses, memory);
            } else {
                read(accesses, memory, AccessOccurrence::Always);
                if arithmetic != ArithmeticOperation::Compare {
                    write_current(
                        accesses,
                        at,
                        current,
                        operation.size,
                        AccessOccurrence::Always,
                    );
                }
            }
            write(accesses, Location::Flags, AccessOccurrence::Always);
        }
    }
}

fn destination_memory_accesses(
    operation: DestinationMemoryOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    use DestinationMemoryInstruction::*;
    let occurrence = match operation.instruction {
        Jump(condition) | Call(condition) | Return(condition) => {
            read_condition(accesses, condition);
            match condition {
                Condition::False => return,
                Condition::True => AccessOccurrence::Always,
                _ => AccessOccurrence::Conditional,
            }
        }
        _ => AccessOccurrence::Always,
    };
    // B0 is part of the RET cc opcode, not an XWA operand.
    if !matches!(operation.instruction, Return(_)) {
        address_inputs(accesses, at, operation.destination, occurrence);
    }
    match operation.instruction {
        LoadImmediateByte(_) => {
            memory_write(accesses, operation.destination, 1, AccessOccurrence::Always)
        }
        LoadImmediateWord(_) => {
            memory_write(accesses, operation.destination, 2, AccessOccurrence::Always)
        }
        PopByte => {
            stack_read(accesses, 1);
            memory_write(accesses, operation.destination, 1, AccessOccurrence::Always);
        }
        PopWord => {
            stack_read(accesses, 2);
            memory_write(accesses, operation.destination, 2, AccessOccurrence::Always);
        }
        LoadFromDirect16Byte(source) => {
            memory_read(
                accesses,
                OperandAddress::Direct16(source),
                1,
                AccessOccurrence::Always,
            );
            memory_write(accesses, operation.destination, 1, AccessOccurrence::Always);
        }
        LoadFromDirect16Word(source) => {
            memory_read(
                accesses,
                OperandAddress::Direct16(source),
                2,
                AccessOccurrence::Always,
            );
            memory_write(accesses, operation.destination, 2, AccessOccurrence::Always);
        }
        LoadAddressWord(destination) | LoadAddressLong(destination) => write_current(
            accesses,
            at,
            destination,
            if matches!(operation.instruction, LoadAddressWord(_)) {
                OperandSize::Word
            } else {
                OperandSize::Long
            },
            AccessOccurrence::Always,
        ),
        CarryAccumulator(bit) | BitImmediate { operation: bit, .. } => {
            let variable = matches!(operation.instruction, CarryAccumulator(_));
            if variable {
                read(accesses, accumulator(at), AccessOccurrence::Always);
            }
            bit_operation(
                accesses,
                Location::Memory(MemoryLocation {
                    address: EffectiveAddress::Operand(operation.destination),
                    byte_len: 1,
                }),
                bit,
                if variable {
                    AccessOccurrence::Conditional
                } else {
                    AccessOccurrence::Always
                },
            )
        }
        LoadFromCurrent { size, source } => {
            read_current(accesses, at, source, size, AccessOccurrence::Always);
            memory_write(
                accesses,
                operation.destination,
                size.byte_len() as u8,
                AccessOccurrence::Always,
            );
        }
        Jump(_) => {}
        Call(_) => stack_access(accesses, 4, AccessKind::Write, occurrence),
        Return(_) => stack_access(accesses, 4, AccessKind::Read, occurrence),
    }
}

fn register_location(at: AnalysisPoint, register: RegisterEncoding, size: OperandSize) -> Location {
    Location::Register(match register {
        RegisterEncoding::Current(register) => RegisterLocation::Current {
            bank: at.current_bank,
            register,
            size,
        },
        RegisterEncoding::Extended(register) => {
            let register = match at.current_bank {
                CurrentBank::Unknown => register,
                CurrentBank::Known(bank) => {
                    GeneralRegister::new(absolute_code(register.code(), bank & 3))
                        .expect("resolving a bank preserves mapped storage")
                }
            };
            RegisterLocation::Extended { register, size }
        }
    })
}

fn accumulator(at: AnalysisPoint) -> Location {
    match at.current_bank {
        CurrentBank::Known(_) => {
            current_location(at, CurrentRegister::from_index(1), OperandSize::Byte)
        }
        CurrentBank::Unknown => Location::Implicit(ImplicitState::Accumulator),
    }
}

fn current_location(at: AnalysisPoint, register: CurrentRegister, size: OperandSize) -> Location {
    register_location(at, RegisterEncoding::Current(register), size)
}

fn read_current(
    accesses: &mut Vec<LocationAccess<Location>>,
    at: AnalysisPoint,
    register: CurrentRegister,
    size: OperandSize,
    occurrence: AccessOccurrence,
) {
    read(accesses, current_location(at, register, size), occurrence);
}

fn write_current(
    accesses: &mut Vec<LocationAccess<Location>>,
    at: AnalysisPoint,
    register: CurrentRegister,
    size: OperandSize,
    occurrence: AccessOccurrence,
) {
    write(accesses, current_location(at, register, size), occurrence);
}

fn address_inputs(
    accesses: &mut Vec<LocationAccess<Location>>,
    at: AnalysisPoint,
    address: OperandAddress,
    occurrence: AccessOccurrence,
) {
    let extended =
        |register, size| register_location(at, RegisterEncoding::Extended(register), size);
    match address {
        OperandAddress::CurrentIndirect(register)
        | OperandAddress::CurrentDisplacement { base: register, .. } => {
            read_current(accesses, at, register, OperandSize::Long, occurrence);
        }
        OperandAddress::Register(register)
        | OperandAddress::RegisterDisplacement { base: register, .. } => {
            read(accesses, extended(register, OperandSize::Long), occurrence);
        }
        OperandAddress::IndexedByte { base, index }
        | OperandAddress::IndexedWord { base, index } => {
            let size = if matches!(address, OperandAddress::IndexedByte { .. }) {
                OperandSize::Byte
            } else {
                OperandSize::Word
            };
            read(accesses, extended(base, OperandSize::Long), occurrence);
            read(accesses, extended(index, size), occurrence);
        }
        OperandAddress::PreDecrement { register, .. }
        | OperandAddress::PostIncrement { register, .. } => {
            let pointer = extended(register, OperandSize::Long);
            read(accesses, pointer, occurrence);
            write(accesses, pointer, occurrence);
        }
        OperandAddress::Direct8(_)
        | OperandAddress::Direct16(_)
        | OperandAddress::Direct24(_)
        | OperandAddress::PcRelative(_) => {}
    }
}

fn arithmetic_inputs(accesses: &mut Vec<LocationAccess<Location>>, operation: ArithmeticOperation) {
    if matches!(
        operation,
        ArithmeticOperation::AddCarry | ArithmeticOperation::SubtractCarry
    ) {
        read(accesses, Location::CarryFlag, AccessOccurrence::Always);
    }
}

fn shift_inputs(accesses: &mut Vec<LocationAccess<Location>>, operation: ShiftOperation) {
    if matches!(
        operation,
        ShiftOperation::RotateLeftCarry | ShiftOperation::RotateRightCarry
    ) {
        read(accesses, Location::CarryFlag, AccessOccurrence::Always);
    }
}

fn bit_operation(
    accesses: &mut Vec<LocationAccess<Location>>,
    target: Location,
    operation: BitOperation,
    carry_store: AccessOccurrence,
) {
    match operation {
        BitOperation::AndCarry
        | BitOperation::OrCarry
        | BitOperation::XorCarry
        | BitOperation::LoadCarry => {
            read(accesses, target, AccessOccurrence::Always);
            if operation != BitOperation::LoadCarry {
                read(accesses, Location::CarryFlag, AccessOccurrence::Always);
            }
            write(accesses, Location::CarryFlag, AccessOccurrence::Always);
        }
        BitOperation::StoreCarry => {
            // CPU900H-145. On an out-of-byte selection no value is
            // merged. The selector itself always consumes A, even in
            // STCF A,A or when an extended operand also names A.
            read(accesses, Location::CarryFlag, carry_store);
            if carry_store == AccessOccurrence::Always
                || !accesses.iter().any(|a| {
                    a.kind == AccessKind::Read
                        && a.occurrence == AccessOccurrence::Always
                        && storage_relation(&a.location, &target) == StorageRelation::Same
                })
            {
                read(accesses, target, carry_store);
            }
            write(accesses, target, carry_store);
        }
        BitOperation::Reset | BitOperation::Set | BitOperation::Change => {
            read_write(accesses, target)
        }
        BitOperation::Test | BitOperation::TestAndSet => {
            read(accesses, target, AccessOccurrence::Always);
            if operation == BitOperation::TestAndSet {
                write(accesses, target, AccessOccurrence::Always);
            }
            write_flags(accesses, NON_CARRY);
        }
    }
}

// CPU900H-159–166. Include undefined outputs in the clobber set,
// but leave unchanged bits out unless they supply an input.
const NON_CARRY: &[Location] = &[
    Location::SignFlag,
    Location::ZeroFlag,
    Location::HalfCarryFlag,
    Location::ParityOverflowFlag,
    Location::SubtractFlag,
];

fn write_flags(accesses: &mut Vec<LocationAccess<Location>>, flags: &[Location]) {
    for &flag in flags {
        write(accesses, flag, AccessOccurrence::Always);
    }
}

fn read_condition(accesses: &mut Vec<LocationAccess<Location>>, condition: Condition) {
    use Condition::*;
    use Location::{CarryFlag, ParityOverflowFlag, SignFlag, ZeroFlag};
    // The condition is evaluated first. Each input bit is distinct, so no
    // scan through the already collected operands is needed here.
    let mut input = |location| {
        accesses.push(LocationAccess {
            location,
            kind: AccessKind::Read,
            occurrence: AccessOccurrence::Always,
        })
    };
    match condition {
        False | True => {}
        LessThan | GreaterOrEqual | LessOrEqual | GreaterThan => {
            input(SignFlag);
            input(ParityOverflowFlag);
            if matches!(condition, LessOrEqual | GreaterThan) {
                input(ZeroFlag);
            }
        }
        UnsignedLessOrEqual | UnsignedGreaterThan => {
            input(CarryFlag);
            input(ZeroFlag);
        }
        ParityEvenOrOverflow | ParityOddOrNoOverflow => input(ParityOverflowFlag),
        Minus | Plus => input(SignFlag),
        Zero | NotZero => input(ZeroFlag),
        Carry | NotCarry => input(CarryFlag),
    }
}

fn memory_read(
    accesses: &mut Vec<LocationAccess<Location>>,
    address: OperandAddress,
    byte_len: u8,
    occurrence: AccessOccurrence,
) {
    read(
        accesses,
        Location::Memory(MemoryLocation {
            address: EffectiveAddress::Operand(address),
            byte_len,
        }),
        occurrence,
    );
}

fn memory_write(
    accesses: &mut Vec<LocationAccess<Location>>,
    address: OperandAddress,
    byte_len: u8,
    occurrence: AccessOccurrence,
) {
    write(
        accesses,
        Location::Memory(MemoryLocation {
            address: EffectiveAddress::Operand(address),
            byte_len,
        }),
        occurrence,
    );
}

fn stack_read(accesses: &mut Vec<LocationAccess<Location>>, byte_len: u8) {
    stack_access(
        accesses,
        byte_len,
        AccessKind::Read,
        AccessOccurrence::Always,
    );
}

fn stack_write(accesses: &mut Vec<LocationAccess<Location>>, byte_len: u8) {
    stack_access(
        accesses,
        byte_len,
        AccessKind::Write,
        AccessOccurrence::Always,
    );
}

fn stack_access(
    accesses: &mut Vec<LocationAccess<Location>>,
    byte_len: u8,
    kind: AccessKind,
    occurrence: AccessOccurrence,
) {
    let sp = Location::Implicit(ImplicitState::StackPointer);
    read(accesses, sp, occurrence);
    add_access(
        accesses,
        Location::Memory(MemoryLocation {
            address: match kind {
                AccessKind::Write => EffectiveAddress::StackPush,
                AccessKind::Read => EffectiveAddress::Stack,
            },
            byte_len,
        }),
        kind,
        occurrence,
    );
    write(accesses, sp, occurrence);
}

fn read_write_implicit(accesses: &mut Vec<LocationAccess<Location>>, state: ImplicitState) {
    read_write(accesses, Location::Implicit(state));
}

fn read_write(accesses: &mut Vec<LocationAccess<Location>>, location: Location) {
    read(accesses, location, AccessOccurrence::Always);
    write(accesses, location, AccessOccurrence::Always);
}

fn direct_address(address: OperandAddress) -> Option<u32> {
    match address {
        OperandAddress::Direct8(address) => Some(u32::from(address)),
        OperandAddress::Direct16(address) => Some(u32::from(address)),
        OperandAddress::Direct24(address) => Some(address & 0x00ff_ffff),
        _ => None,
    }
}

// CPU900H §3.1 and TMP95C061B §3.2. A0..A23 carry the data
// address. The number of bytes encoding the starting address does
// not constrain the remainder of the transfer.
const DATA_SPACE: u32 = 1 << 24;

fn data_parts(address: u32, len: u8) -> [(u32, u8); 2] {
    let first = (DATA_SPACE - address).min(u32::from(len)) as u8;
    [(address, first), (0, len - first)]
}

fn static_references(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &[LocationAccess<Location>],
) -> Vec<StaticReference<Reference>> {
    use DestinationMemoryInstruction::{LoadAddressLong, LoadAddressWord};
    let mut references = Vec::new();
    if let Instruction::DestinationMemory(DestinationMemoryOperation {
        instruction: LoadAddressWord(_) | LoadAddressLong(_),
        destination,
    }) = *instruction
    {
        let address = match destination {
            // LDAR uses the end of d16, before the final register byte.
            OperandAddress::PcRelative(d) => Some(relative(at, 4 + i32::from(d)).location),
            other => direct_address(other),
        };
        if let Some(address) = address {
            references.push(StaticReference {
                target: Reference::Address(address),
                kind: ReferenceKind::Address,
                occurrence: AccessOccurrence::Always,
            });
        }
    }

    // Both ends of a direct copy and both directions of a read-modify-write
    // follow from the access facts. Indirect addresses stay symbolic.
    for access in accesses {
        if let Location::Memory(MemoryLocation {
            address: EffectiveAddress::Operand(operand),
            byte_len,
        }) = access.location
            && let Some(address) = direct_address(operand)
        {
            for (address, byte_len) in data_parts(address, byte_len) {
                if byte_len == 0 {
                    continue;
                }
                references.push(StaticReference {
                    target: Reference::Memory { address, byte_len },
                    kind: match access.kind {
                        AccessKind::Read => ReferenceKind::Read,
                        AccessKind::Write => ReferenceKind::Write,
                    },
                    occurrence: access.occurrence,
                });
            }
        }
    }
    references
}

fn read(
    accesses: &mut Vec<LocationAccess<Location>>,
    location: Location,
    occurrence: AccessOccurrence,
) {
    add_access(accesses, location, AccessKind::Read, occurrence);
}

fn write(
    accesses: &mut Vec<LocationAccess<Location>>,
    location: Location,
    occurrence: AccessOccurrence,
) {
    add_access(accesses, location, AccessKind::Write, occurrence);
}

fn add_access(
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

const INTNEST: Location = Location::ControlRegisterWord(0x3c);

fn control_location(code: u8, size: OperandSize) -> Location {
    match size {
        OperandSize::Byte => Location::ControlRegister(code),
        OperandSize::Word => Location::ControlRegisterWord(code),
        OperandSize::Long => Location::ControlRegisterLong(code),
    }
}

// CPU900H-46. Control selectors are byte offsets in their own address
// space. General-register bank selection has no effect on these views.
fn control_span(location: Location) -> Option<(u32, u8)> {
    match location {
        Location::ControlRegister(c) => Some((c.into(), 1)),
        Location::ControlRegisterWord(c) => Some((c.into(), 2)),
        Location::ControlRegisterLong(c) => Some((c.into(), 4)),
        _ => None,
    }
}

pub(crate) fn storage_relation(left: &Location, right: &Location) -> StorageRelation {
    use StorageRelation::*;
    if let (Location::Memory(a), Location::Memory(b)) = (left, right)
        && (matches!(a.address, EffectiveAddress::StackWithUpdate(_))
            || matches!(b.address, EffectiveAddress::StackWithUpdate(_)))
    {
        return Unknown;
    }
    if left == right {
        return Same;
    }
    if let (Some(a), Some(b)) = (register_span(*left), register_span(*right)) {
        return register_relation(a, b);
    }
    if let (Some((a, m)), Some((b, n))) = (control_span(*left), control_span(*right)) {
        return range_relation(a, m, b, n);
    }
    use ImplicitState::{InterruptMask, RegisterFilePointer};
    match (left, right) {
        (Location::Status | Location::Flags, bit) | (bit, Location::Status | Location::Flags)
            if bit.is_flag_bit() =>
        {
            Overlapping
        }
        (Location::Status, Location::Flags)
        | (Location::Flags, Location::Status)
        | (Location::Status, Location::Implicit(RegisterFilePointer | InterruptMask))
        | (Location::Implicit(RegisterFilePointer | InterruptMask), Location::Status) => {
            Overlapping
        }
        (Location::Memory(left), Location::Memory(right)) => memory_relation(*left, *right),
        _ => Disjoint,
    }
}

// CPU900H-42, -45. Express each view as (first extended byte code, byte count).
fn register_span(location: Location) -> Option<(u8, u8)> {
    let (code, size) = match location {
        Location::Implicit(ImplicitState::Accumulator) => (0xe0, OperandSize::Byte),
        Location::Implicit(ImplicitState::StackPointer) => (0xfc, OperandSize::Long),
        Location::Register(RegisterLocation::Extended { register, size }) => {
            (register.code(), size)
        }
        Location::Register(RegisterLocation::Current {
            bank,
            register,
            size,
        }) => {
            let index = register.index();
            let offset = match size {
                // W,A then B,C then D,E then H,L, high byte first in each pair.
                OperandSize::Byte => 4 * (index / 2) + (1 - index % 2),
                OperandSize::Word | OperandSize::Long => 4 * index,
            };
            let code = match bank {
                CurrentBank::Known(n) if offset < 16 => (n & 3) * 16 + offset,
                // E0..EF is the current bank. F0..FF is always fixed.
                _ => 0xe0 + offset,
            };
            (code, size)
        }
        _ => return None,
    };
    Some((code, size.byte_len() as u8))
}

// CPU900H-10, -45. Relative codes denote the previous or current
// bank. Resolve them when projecting a placed access. For an unknown
// bank the same mapping is used across all four alternatives.
fn absolute_code(code: u8, bank: u8) -> u8 {
    match code {
        0xd0..=0xdf => (bank.wrapping_sub(1) & 3) * 16 + (code & 15),
        0xe0..=0xef => bank * 16 + (code & 15),
        _ => code,
    }
}

fn register_relation((left, left_len): (u8, u8), (right, right_len): (u8, u8)) -> StorageRelation {
    let at_bank = |bank| {
        range_relation(
            u32::from(absolute_code(left, bank)),
            left_len,
            u32::from(absolute_code(right, bank)),
            right_len,
        )
    };
    let first = at_bank(0);
    if (1..4).all(|bank| at_bank(bank) == first) {
        first
    } else {
        StorageRelation::Unknown
    }
}

fn memory_relation(left: MemoryLocation, right: MemoryLocation) -> StorageRelation {
    if let (Some(a), Some(b)) = (left.stack_offset(), right.stack_offset()) {
        return range_relation(a as u32, left.byte_len, b as u32, right.byte_len);
    }
    if left.address == right.address {
        return StorageRelation::Overlapping;
    }
    if let (
        EffectiveAddress::SoftwareInterruptVector(a),
        EffectiveAddress::SoftwareInterruptVector(b),
    ) = (left.address, right.address)
    {
        return range_relation(
            4 * u32::from(a),
            left.byte_len,
            4 * u32::from(b),
            right.byte_len,
        );
    }
    let (
        EffectiveAddress::Operand(left_address_mode),
        EffectiveAddress::Operand(right_address_mode),
    ) = (left.address, right.address)
    else {
        return StorageRelation::Unknown;
    };
    match (
        direct_address(left_address_mode),
        direct_address(right_address_mode),
    ) {
        (Some(left_address), Some(right_address)) => {
            data_relation(left_address, left.byte_len, right_address, right.byte_len)
        }
        _ => StorageRelation::Unknown,
    }
}

fn data_relation(a: u32, n: u8, b: u32, m: u8) -> StorageRelation {
    let distance = |from: u32, to: u32| to.wrapping_sub(from) & (DATA_SPACE - 1);
    if a == b && n == m {
        StorageRelation::Same
    } else if distance(a, b) < u32::from(n) || distance(b, a) < u32::from(m) {
        StorageRelation::Overlapping
    } else {
        StorageRelation::Disjoint
    }
}

fn range_relation(
    left_address: u32,
    left_len: u8,
    right_address: u32,
    right_len: u8,
) -> StorageRelation {
    if left_address == right_address && left_len == right_len {
        return StorageRelation::Same;
    }
    let overlaps = (0..u32::from(left_len)).any(|left_offset| {
        (0..u32::from(right_len)).any(|right_offset| {
            left_address.wrapping_add(left_offset) == right_address.wrapping_add(right_offset)
        })
    });
    if overlaps {
        StorageRelation::Overlapping
    } else {
        StorageRelation::Disjoint
    }
}
