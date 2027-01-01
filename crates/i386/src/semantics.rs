//! Complete static meaning shared by the Intel 80386 code-size profiles.

mod flag_stack;
#[cfg(kani)]
mod proofs;

use typed_isa_core::{
    AccessKind, AccessOccurrence, ControlAction, ControlBoundary, ControlTarget, LocationAccess,
    ReferenceKind, StaticReference, StorageRelation,
};

use crate::{
    Address16Base, AddressSize, BinaryOperation, BitOperation, CodeLocation, Condition,
    ControlRegister, CoprocessorOperation, DebugRegister, DescriptorOperation, Displacement,
    EffectiveAddress, EncodeError, FarPointer, GeneralRegister, I386Profile, Immediate,
    Instruction, MemoryOperand, MemoryWidth, Operand, OperandSize, Operation, Prefix, Register8,
    Register16, Register32, RelativeDisplacement, SegmentRegister, ShiftOperation, StringOperation,
    TestRegister, UnaryOperation,
};

/// Interrupt-recognition state relevant to the successor of `sti` and SS loads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InterruptState {
    /// Maskable interrupts are recognized at ordinary instruction boundaries.
    Enabled,
    /// IF is clear.
    Disabled,
    /// `sti` has set IF, but recognition starts after the following instruction.
    EnableAfterNextInstruction,
    /// Loading SS inhibits recognition while IF remains set.
    InhibitedAfterStackSegmentLoad,
    /// Loading SS inhibits recognition while IF remains clear.
    InhibitedWithFlagClear,
    /// Loading SS inhibits recognition with an unknown IF.
    InhibitedWithUnknownFlag,
    /// A FLAGS restore made the state unavailable to static analysis.
    Unknown,
}

impl InterruptState {
    /// The architectural IF bit, independent of any recognition delay.
    pub const fn enable_flag(self) -> Option<bool> {
        match self {
            Self::Disabled | Self::InhibitedWithFlagClear => Some(false),
            Self::Unknown | Self::InhibitedWithUnknownFlag => None,
            Self::Enabled
            | Self::EnableAfterNextInstruction
            | Self::InhibitedAfterStackSegmentLoad => Some(true),
        }
    }

    /// Whether IF and the instruction delay permit INTR at this boundary.
    /// An actual request and its delivery are outside the model.
    pub const fn accepts_maskable(self) -> Option<bool> {
        match self {
            Self::Enabled => Some(true),
            Self::Unknown => None,
            _ => Some(false),
        }
    }
}

/// Placed 80386 instruction and descriptor-derived context needed by static analysis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnalysisPoint {
    /// Segmented architectural instruction location.
    pub location: CodeLocation,
    /// Known interrupt-recognition state.
    pub interrupt_state: InterruptState,
    /// Stack-address size selected by the SS descriptor's B bit.
    pub stack_address_size: AddressSize,
}

impl AnalysisPoint {
    /// Constructs an 80386 static-analysis point.
    pub const fn new(
        location: CodeLocation,
        interrupt_state: InterruptState,
        stack_address_size: AddressSize,
    ) -> Self {
        Self {
            location,
            interrupt_state,
            stack_address_size,
        }
    }
}

/// Runtime-derived 80386 control destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndirectTarget {
    /// Near offset read through a register or memory operand.
    Near(Operand),
    /// Far selector and offset read from memory.
    Far(EffectiveAddress),
    /// Near return offset popped from the current stack.
    NearReturn(OperandSize),
    /// Far return selector and offset popped from the current stack.
    FarReturn(OperandSize),
    /// EFLAGS plus CS:EIP restored by `iret`.
    InterruptReturn(OperandSize),
    /// Handler selected from the interrupt descriptor table.
    InterruptVector(u8),
}

/// Synchronous boundary or wait state defined by the 80386 profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// Divide error, vector zero.
    DivideError,
    /// BOUND range exception, vector five.
    BoundRange,
    /// Software interrupt with the encoded vector.
    Interrupt(u8),
    /// Conditional overflow interrupt, vector four.
    Overflow,
    /// Halt until an enabled interrupt, NMI, or reset.
    Halt,
    /// Synchronization with the external numeric coprocessor.
    NumericProcessorWait,
}

/// Individually meaningful EFLAGS bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Flag {
    /// Carry flag.
    Carry,
    /// Parity flag.
    Parity,
    /// Auxiliary-carry flag.
    AuxiliaryCarry,
    /// Zero flag.
    Zero,
    /// Sign flag.
    Sign,
    /// Trap flag.
    Trap,
    /// Interrupt-enable flag.
    InterruptEnable,
    /// Direction flag.
    Direction,
    /// Overflow flag.
    Overflow,
    /// Nested-task flag.
    NestedTask,
    /// Resume flag.
    Resume,
    /// Virtual-8086-mode flag.
    Virtual8086,
}

/// Segment identity retained for a symbolic memory location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SegmentSelection {
    /// Runtime value of a segment register.
    Register(SegmentRegister),
    /// The current code selector known from placement.
    CurrentCode(u16),
}

/// Symbolic offset rule within a selected segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OffsetAddress {
    /// ModR/M effective address or a BP/EBP-relative implicit frame access.
    Effective(EffectiveAddress),
    /// A register selects a word or doubleword in a memory bit string.
    /// For width `w` in bytes, add `w * floor(index / (8 * w))` to the base.
    BitString {
        /// Address of the unit containing bit zero.
        base: EffectiveAddress,
        /// Signed word or doubleword bit offset.
        index: GeneralRegister,
    },
    /// The incoming SP or ESP selected by SS, as used by a pop.
    Stack(AddressSize),
    /// First byte relative to the incoming stack pointer. A push starts
    /// below that pointer by the number of bytes transferred.
    StackRelative {
        /// Width of the stack pointer selected by the SS descriptor.
        size: AddressSize,
        /// Signed byte offset from the incoming pointer.
        displacement: i16,
    },
    /// Source index selected by the instruction address size.
    StringSource(AddressSize),
    /// Destination index selected by the instruction address size.
    StringDestination(AddressSize),
    /// `BX + zero-extended AL` modulo 2^16 for 16-bit-address `xlat`.
    Translate,
    /// `EBX + zero-extended AL` modulo 2^32 for 32-bit-address `xlat`.
    Translate32,
}

/// Symbolic segmented 80386 memory storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemoryLocation {
    /// Segment source.
    pub segment: SegmentSelection,
    /// Offset expression.
    pub offset: OffsetAddress,
    /// Exact operand class or an instruction-defined contiguous byte extent.
    pub extent: MemoryExtent,
}

/// Extent of one statically described 80386 memory access.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MemoryExtent {
    /// Memory-object class carried by an explicit typed operand.
    Operand(MemoryWidth),
    /// Contiguous byte count established by an implicit access rule.
    KnownBytes(u8),
}

impl MemoryExtent {
    fn stack_bytes(self) -> Option<u8> {
        match self {
            Self::KnownBytes(n) if n != 0 => Some(n),
            Self::Operand(MemoryWidth::Word) => Some(2),
            Self::Operand(MemoryWidth::Doubleword) => Some(4),
            _ => None,
        }
    }
}

/// Stable implicit 80386 state not named by an ordinary instruction operand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImplicitState {
    /// Global descriptor table register.
    GlobalDescriptorTable,
    /// Interrupt descriptor table register.
    InterruptDescriptorTable,
    /// Local descriptor table register.
    LocalDescriptorTable,
    /// Task register.
    TaskRegister,
    /// Descriptor and privilege checks used by protected-mode operations.
    DescriptorEnvironment,
    /// External numeric-coprocessor state.
    Coprocessor,
    /// Bus lock asserted by the LOCK prefix or implicitly by a memory exchange.
    BusLock,
}

/// Symbolic I/O port selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortLocation {
    /// Immediate eight-bit port number.
    Immediate(u8),
    /// Runtime port number in DX.
    DataRegister,
}

/// 80386 architectural storage or externally visible resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// Typed byte, word, or doubleword view of a general register.
    GeneralRegister(GeneralRegister),
    /// Segment register.
    SegmentRegister(SegmentRegister),
    /// Control register.
    ControlRegister(ControlRegister),
    /// Debug register.
    DebugRegister(DebugRegister),
    /// Test register.
    TestRegister(TestRegister),
    /// Whole EFLAGS storage.
    Flags,
    /// One EFLAGS bit.
    Flag(Flag),
    /// EFLAGS bits 13:12. This two-bit field is separate from the single-bit flags.
    IoPrivilegeLevel,
    /// Symbolic segmented memory.
    Memory(MemoryLocation),
    /// Symbolic I/O port and transfer width.
    Port {
        /// Port-number rule.
        port: PortLocation,
        /// Transfer width in bytes.
        byte_len: u8,
    },
    /// Stable implicit state.
    Implicit(ImplicitState),
}

/// Statically resolved 80386 reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Contiguous I/O bytes starting at an immediate port number.
    Port {
        /// Encoded start port, zero-extended in the I/O address space.
        port: u8,
        /// Number of bytes transferred.
        byte_len: u8,
    },
    /// Direct offset within a segment selected by an architectural register.
    Memory {
        /// Segment source.
        segment: SegmentSelection,
        /// Direct segment offset.
        offset: u32,
        /// Semantic width or object class.
        width: MemoryWidth,
    },
    /// Direct effective offset produced without claiming a data access.
    Offset(u32),
}

/// Failure to form sound profile-specific static facts.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SemanticError {
    /// The instruction cannot be encoded by the selected code-size profile.
    #[error(transparent)]
    Encode(#[from] EncodeError),
}

/// Shared control-flow result specialized with 80386 vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<AnalysisPoint, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with 80386 vocabulary.
pub type InstructionSemantics = typed_isa_core::InstructionSemantics<
    AnalysisPoint,
    IndirectTarget,
    Boundary,
    Location,
    Reference,
>;

pub(crate) fn semantics<Profile: I386Profile<EncodeError = EncodeError>>(
    instruction: &Instruction,
    at: AnalysisPoint,
) -> Result<InstructionSemantics, SemanticError> {
    // The instruction must fit before calculating a possibly wrapping successor.
    let byte_len = Profile::encode_one(instruction, &at.location)?.len().get();
    let end = successor(instruction, at, byte_len);
    let mut accesses = Vec::new();
    let mut references = Vec::new();
    derive_accesses(instruction, at, &mut accesses, &mut references);
    Ok(InstructionSemantics {
        control_flow: control_flow(instruction, at, end),
        location_accesses: accesses,
        static_references: references,
    })
}

fn successor(instruction: &Instruction, mut at: AnalysisPoint, byte_len: usize) -> AnalysisPoint {
    // PRM §§9.2.2 and 9.2.4. An SS load masks recognition for
    // one boundary without changing IF. LSS itself has no delay (§3.10).
    let enable = at.interrupt_state.enable_flag();
    let state = match instruction.operation() {
        Operation::ClearInterrupt => InterruptState::Disabled,
        Operation::SetInterrupt => InterruptState::EnableAfterNextInstruction,
        Operation::PopFlags | Operation::InterruptReturn => InterruptState::Unknown,
        Operation::Move | Operation::Pop
            if matches!(
                instruction.operands().first(),
                Some(Operand::SegmentRegister(SegmentRegister::Ss))
            ) =>
        {
            match enable {
                Some(false) => InterruptState::InhibitedWithFlagClear,
                None => InterruptState::InhibitedWithUnknownFlag,
                Some(true) => InterruptState::InhibitedAfterStackSegmentLoad,
            }
        }
        _ => match enable {
            Some(true) => InterruptState::Enabled,
            Some(false) => InterruptState::Disabled,
            None => InterruptState::Unknown,
        },
    };
    // Retain the full end offset until the edge selects IP or EIP.
    at.location = CodeLocation::new(
        at.location.selector(),
        at.location.offset().wrapping_add(byte_len as u32),
    );
    at.interrupt_state = state;
    at
}

fn relative_point(mut end: AnalysisPoint, size: OperandSize, displacement: i32) -> AnalysisPoint {
    let offset = end.location.offset().wrapping_add_signed(displacement);
    let offset = match size {
        OperandSize::Word => offset & 0xffff,
        OperandSize::Doubleword => offset,
        OperandSize::Byte => unreachable!("a short displacement still produces IP or EIP"),
    };
    end.location = CodeLocation::new(end.location.selector(), offset);
    end
}

// A 32-bit near CALL ending at offset 0xffff in 16-bit code must
// retain the carry into bit 16 of its return offset.
fn call_edges(
    instruction: &Instruction,
    end: AnalysisPoint,
) -> (ControlTarget<AnalysisPoint, IndirectTarget>, AnalysisPoint) {
    (
        control_target(instruction, end),
        relative_point(end, effective_operand_size(instruction), 0),
    )
}

fn control_flow(instruction: &Instruction, at: AnalysisPoint, end: AnalysisPoint) -> ControlFlow {
    // The code default governs the sequential edge.
    let next = relative_point(end, instruction.code_mode().default_operand_size(), 0);
    let operation = instruction.operation();
    match operation {
        Operation::Call => {
            let (target, return_site) = call_edges(instruction, end);
            ControlFlow {
                action: ControlAction::LinkedTransfer {
                    target,
                    return_site,
                },
                fallthrough: None,
                delay_slot: None,
            }
        }
        Operation::Jump
        | Operation::ConditionalJump(_)
        | Operation::Loop(_)
        | Operation::JumpCounterZero => ControlFlow {
            action: ControlAction::Transfer {
                target: control_target(instruction, end),
            },
            fallthrough: (operation != Operation::Jump).then_some(next),
            delay_slot: None,
        },
        Operation::ReturnNear => ControlFlow {
            action: ControlAction::Return {
                target: IndirectTarget::NearReturn(effective_operand_size(instruction)),
            },
            fallthrough: None,
            delay_slot: None,
        },
        Operation::ReturnFar => ControlFlow {
            action: ControlAction::Return {
                target: IndirectTarget::FarReturn(effective_operand_size(instruction)),
            },
            fallthrough: None,
            delay_slot: None,
        },
        Operation::Interrupt => trap_flow(
            Boundary::Interrupt(interrupt_vector(instruction)),
            interrupt_vector(instruction),
            next,
            next,
            false,
        ),
        Operation::InterruptOnOverflow => trap_flow(Boundary::Overflow, 4, next, next, true),
        Operation::InterruptReturn => ControlFlow {
            action: ControlAction::ExceptionReturn {
                target: IndirectTarget::InterruptReturn(effective_operand_size(instruction)),
            },
            fallthrough: None,
            delay_slot: None,
        },
        Operation::Bound => trap_flow(Boundary::BoundRange, 5, at, next, true),
        Operation::Unary(UnaryOperation::DivideUnsigned | UnaryOperation::DivideSigned) => {
            trap_flow(Boundary::DivideError, 0, at, next, true)
        }
        Operation::AsciiAdjustAfterMultiply if immediate_byte(instruction) == Some(0) => {
            trap_flow(Boundary::DivideError, 0, at, next, false)
        }
        Operation::Halt => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Wait {
                kind: Boundary::Halt,
                resume: next,
            }),
            fallthrough: None,
            delay_slot: None,
        },
        Operation::Wait => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Wait {
                kind: Boundary::NumericProcessorWait,
                resume: next,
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

fn trap_flow(
    kind: Boundary,
    vector: u8,
    resume: AnalysisPoint,
    next: AnalysisPoint,
    conditional: bool,
) -> ControlFlow {
    ControlFlow {
        action: ControlAction::Boundary(ControlBoundary::Trap {
            kind,
            target: Some(ControlTarget::Indirect(IndirectTarget::InterruptVector(
                vector,
            ))),
            resume: Some(resume),
        }),
        fallthrough: conditional.then_some(next),
        delay_slot: None,
    }
}

fn control_target(
    instruction: &Instruction,
    end: AnalysisPoint,
) -> ControlTarget<AnalysisPoint, IndirectTarget> {
    match &instruction.operands()[0] {
        Operand::Relative(displacement) => {
            let signed = match *displacement {
                RelativeDisplacement::Byte(value) => i32::from(value),
                RelativeDisplacement::Word(value) => i32::from(value),
                RelativeDisplacement::Doubleword(value) => value,
            };
            ControlTarget::Direct(relative_point(
                end,
                effective_operand_size(instruction),
                signed,
            ))
        }
        Operand::FarPointer(FarPointer::Word { offset, segment }) => {
            ControlTarget::Direct(AnalysisPoint {
                location: CodeLocation::new(*segment, u32::from(*offset)),
                ..end
            })
        }
        Operand::FarPointer(FarPointer::Doubleword { offset, segment }) => {
            ControlTarget::Direct(AnalysisPoint {
                location: CodeLocation::new(*segment, *offset),
                ..end
            })
        }
        Operand::Memory(memory)
            if matches!(
                memory.width(),
                MemoryWidth::FarPointerWord | MemoryWidth::FarPointerDoubleword
            ) =>
        {
            ControlTarget::Indirect(IndirectTarget::Far(memory.address()))
        }
        operand => ControlTarget::Indirect(IndirectTarget::Near(operand.clone())),
    }
}

fn derive_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    // PRM XCHG, p. 409. An implicit lock and an explicit F0 describe one bus transaction.
    let memory_exchange = instruction.operation() == Operation::Exchange
        && instruction
            .operands()
            .iter()
            .any(|o| matches!(o, Operand::Memory(_)));
    if memory_exchange || instruction.prefixes().as_slice().contains(&Prefix::Lock) {
        write(
            accesses,
            Location::Implicit(ImplicitState::BusLock),
            AccessOccurrence::Always,
        );
    }
    match instruction.operation() {
        Operation::Binary(operation) => {
            binary_accesses(instruction, operation, at, accesses, references)
        }
        Operation::Unary(operation) => {
            unary_accesses(instruction, operation, at, accesses, references)
        }
        Operation::Shift(operation) => {
            shift_accesses(instruction, operation, at, accesses, references)
        }
        Operation::Bit(operation) => bit_accesses(instruction, operation, at, accesses, references),
        Operation::Descriptor(operation) => {
            descriptor_accesses(instruction, operation, at, accesses, references)
        }
        Operation::Move | Operation::MoveSignExtend | Operation::MoveZeroExtend => {
            read_operand(
                &instruction.operands()[1],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            // The 80386 specifies undefined arithmetic flags for MOV
            // to or from a control, debug or test register (PRM p. 347).
            if instruction.operands().iter().any(|operand| {
                matches!(
                    operand,
                    Operand::ControlRegister(_)
                        | Operand::DebugRegister(_)
                        | Operand::TestRegister(_)
                )
            }) {
                write_arithmetic_flags(accesses, AccessOccurrence::Always);
            }
        }
        Operation::MultiplySigned => {
            // 0F AF uses the old destination and r/m. For 69 and 6B
            // the factors are r/m and the immediate (PRM p. 300).
            let [.., left, right] = instruction.operands() else {
                unreachable!("explicit-destination IMUL requires two factors")
            };
            for operand in [left, right] {
                read_operand(operand, at, AccessOccurrence::Always, accesses, references);
            }
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            write_arithmetic_flags(accesses, AccessOccurrence::Always);
        }
        Operation::Exchange => {
            for operand in instruction.operands() {
                read_write_operand(operand, at, AccessOccurrence::Always, accesses, references);
            }
        }
        Operation::LoadEffectiveAddress => {
            let Operand::Memory(memory) = instruction.operands()[1] else {
                unreachable!()
            };
            address_inputs(memory, false, AccessOccurrence::Always, accesses);
            add_direct_reference(
                memory,
                at,
                ReferenceKind::Address,
                AccessOccurrence::Always,
                references,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
        }
        Operation::LoadPointer(segment) => {
            read_operand(
                &instruction.operands()[1],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            write(
                accesses,
                Location::SegmentRegister(segment),
                AccessOccurrence::Always,
            );
        }
        Operation::Push => {
            read_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            push_stack(
                at,
                effective_operand_size(instruction),
                AccessOccurrence::Always,
                accesses,
            );
        }
        Operation::Pop => {
            pop_stack(
                at,
                effective_operand_size(instruction),
                AccessOccurrence::Always,
                accesses,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
        }
        Operation::PushAll => push_all(instruction, at, accesses),
        Operation::PopAll => pop_all(instruction, at, accesses),
        Operation::PushFlags => {
            flag_stack::save_low(accesses, AccessOccurrence::Always);
            push_stack(
                at,
                effective_operand_size(instruction),
                AccessOccurrence::Always,
                accesses,
            );
        }
        Operation::PopFlags => {
            pop_stack(
                at,
                effective_operand_size(instruction),
                AccessOccurrence::Always,
                accesses,
            );
            flag_stack::restore(accesses, None);
        }
        Operation::Bound => {
            read_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            read_operand(
                &instruction.operands()[1],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            flag_stack::exception_entry(instruction, AccessOccurrence::Conditional, accesses);
            push_interrupt_frame(instruction, at, AccessOccurrence::Conditional, accesses);
        }
        Operation::AdjustRequestedPrivilege => {
            let destination = &instruction.operands()[0];
            read_operand(
                destination,
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            read_operand(
                &instruction.operands()[1],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            // PRM ARPL: only raise RPL. The same selector cannot be less privileged than itself.
            if destination != &instruction.operands()[1] {
                write_operand(
                    destination,
                    at,
                    AccessOccurrence::Conditional,
                    accesses,
                    references,
                );
            }
            write_flag(accesses, Flag::Zero, AccessOccurrence::Always);
        }
        Operation::Call | Operation::Jump => {
            let operand = &instruction.operands()[0];
            read_control_operand(operand, at, accesses, references);
            let far = is_far_control_operand(operand);
            let cs = Location::SegmentRegister(SegmentRegister::Cs);
            if instruction.operation() == Operation::Call {
                let size = effective_operand_size(instruction);
                if far {
                    read(accesses, cs, AccessOccurrence::Always);
                    far_procedure_frame(at, size, AccessKind::Write, accesses);
                } else {
                    push_stack(at, size, AccessOccurrence::Always, accesses);
                }
            }
            if far {
                write(accesses, cs, AccessOccurrence::Always);
            }
        }
        Operation::ConditionalJump(condition) => {
            read_condition(accesses, condition, AccessOccurrence::Always);
        }
        Operation::Loop(condition) => loop_accesses(instruction, condition, accesses),
        Operation::JumpCounterZero => {
            read_counter(instruction, accesses, AccessOccurrence::Always);
        }
        Operation::ReturnNear => pop_stack(
            at,
            effective_operand_size(instruction),
            AccessOccurrence::Always,
            accesses,
        ),
        Operation::ReturnFar => {
            far_procedure_frame(
                at,
                effective_operand_size(instruction),
                AccessKind::Read,
                accesses,
            );
            write(
                accesses,
                Location::SegmentRegister(SegmentRegister::Cs),
                AccessOccurrence::Always,
            );
        }
        Operation::Enter => enter_accesses(instruction, at, accesses),
        Operation::Leave => leave_accesses(instruction, at, accesses),
        Operation::Interrupt => {
            flag_stack::exception_entry(instruction, AccessOccurrence::Always, accesses);
            push_interrupt_frame(instruction, at, AccessOccurrence::Always, accesses);
        }
        Operation::InterruptOnOverflow => {
            read_flag(accesses, Flag::Overflow, AccessOccurrence::Always);
            flag_stack::exception_entry(instruction, AccessOccurrence::Conditional, accesses);
            push_interrupt_frame(instruction, at, AccessOccurrence::Conditional, accesses);
        }
        Operation::InterruptReturn => {
            let size = effective_operand_size(instruction);
            stack_access(
                at,
                MemoryExtent::KnownBytes((size.byte_len() * 3) as u8),
                AccessKind::Read,
                AccessOccurrence::Always,
                accesses,
            );
            write(
                accesses,
                Location::SegmentRegister(SegmentRegister::Cs),
                AccessOccurrence::Always,
            );
            flag_stack::restore(accesses, Some(size));
        }
        Operation::Input | Operation::Output => {
            port_accesses(instruction, at, accesses, references)
        }
        Operation::String { operation, width } => {
            string_accesses(instruction, at, operation, width, accesses)
        }
        Operation::SetCondition(condition) => {
            read_condition(accesses, condition, AccessOccurrence::Always);
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
        }
        Operation::ConvertByteToWordOrDoubleword => convert_accumulator(instruction, accesses),
        Operation::ConvertWordOrDoubleword => convert_data_register(instruction, accesses),
        Operation::DecimalAdjustAfterAddition | Operation::DecimalAdjustAfterSubtraction => {
            decimal_adjust(accesses)
        }
        Operation::AsciiAdjustAfterAddition | Operation::AsciiAdjustAfterSubtraction => {
            ascii_adjust(accesses)
        }
        Operation::AsciiAdjustAfterMultiply => {
            read(
                accesses,
                Location::GeneralRegister(GeneralRegister::Byte(Register8::Al)),
                AccessOccurrence::Always,
            );
            if immediate_byte(instruction) == Some(0) {
                flag_stack::exception_entry(instruction, AccessOccurrence::Always, accesses);
                push_interrupt_frame(instruction, at, AccessOccurrence::Always, accesses);
            } else {
                write(
                    accesses,
                    Location::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
                    AccessOccurrence::Always,
                );
                write_arithmetic_flags(accesses, AccessOccurrence::Always);
            }
        }
        Operation::AsciiAdjustBeforeDivision => {
            read_write(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
            );
            write_arithmetic_flags(accesses, AccessOccurrence::Always);
        }
        Operation::Translate => translate_accesses(instruction, at, accesses),
        Operation::StoreAhIntoFlags => store_ah_into_flags(accesses),
        Operation::LoadFlagsIntoAh => load_flags_into_ah(accesses),
        Operation::ClearCarry | Operation::SetCarry => {
            write_flag(accesses, Flag::Carry, AccessOccurrence::Always)
        }
        Operation::ComplementCarry => {
            read_write_flag(accesses, Flag::Carry, AccessOccurrence::Always)
        }
        Operation::ClearDirection | Operation::SetDirection => {
            write_flag(accesses, Flag::Direction, AccessOccurrence::Always)
        }
        Operation::ClearInterrupt | Operation::SetInterrupt => {
            write_flag(accesses, Flag::InterruptEnable, AccessOccurrence::Always)
        }
        Operation::ClearTaskSwitched => {
            read_write(accesses, Location::ControlRegister(ControlRegister::Cr0))
        }
        Operation::LoadMachineStatusWord => {
            read_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            read_write(accesses, Location::ControlRegister(ControlRegister::Cr0));
        }
        Operation::StoreMachineStatusWord => {
            read(
                accesses,
                Location::ControlRegister(ControlRegister::Cr0),
                AccessOccurrence::Always,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
        }
        Operation::CoprocessorEscape(operation) => {
            coprocessor_accesses(instruction, operation, at, accesses, references)
        }
        Operation::Halt | Operation::NoOperation | Operation::Wait => {}
    }
}

fn binary_accesses(
    instruction: &Instruction,
    operation: BinaryOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let [destination, source] = instruction.operands() else {
        unreachable!()
    };
    read_operand(
        destination,
        at,
        AccessOccurrence::Always,
        accesses,
        references,
    );
    read_operand(source, at, AccessOccurrence::Always, accesses, references);
    if !matches!(operation, BinaryOperation::Compare | BinaryOperation::Test) {
        write_operand(
            destination,
            at,
            AccessOccurrence::Always,
            accesses,
            references,
        );
    }
    if matches!(
        operation,
        BinaryOperation::AddWithCarry | BinaryOperation::SubtractWithBorrow
    ) {
        read_flag(accesses, Flag::Carry, AccessOccurrence::Always);
    }
    write_arithmetic_flags(accesses, AccessOccurrence::Always);
}

fn unary_accesses(
    instruction: &Instruction,
    operation: UnaryOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let operand = &instruction.operands()[0];
    read_operand(operand, at, AccessOccurrence::Always, accesses, references);
    match operation {
        UnaryOperation::Increment | UnaryOperation::Decrement => {
            write_operand(operand, at, AccessOccurrence::Always, accesses, references);
            write_inc_dec_flags(accesses, AccessOccurrence::Always);
        }
        UnaryOperation::Negate => {
            write_operand(operand, at, AccessOccurrence::Always, accesses, references);
            write_arithmetic_flags(accesses, AccessOccurrence::Always);
        }
        UnaryOperation::Not => {
            write_operand(operand, at, AccessOccurrence::Always, accesses, references)
        }
        UnaryOperation::MultiplyUnsigned | UnaryOperation::MultiplySigned => {
            implicit_multiply(operand_width(operand), accesses);
            write_arithmetic_flags(accesses, AccessOccurrence::Always);
        }
        UnaryOperation::DivideUnsigned | UnaryOperation::DivideSigned => {
            implicit_divide(operand_width(operand), accesses);
            write_arithmetic_flags(accesses, AccessOccurrence::Conditional);
            flag_stack::exception_entry(instruction, AccessOccurrence::Conditional, accesses);
            push_interrupt_frame(instruction, at, AccessOccurrence::Conditional, accesses);
        }
    }
}

fn shift_accesses(
    instruction: &Instruction,
    operation: ShiftOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let destination = &instruction.operands()[0];
    read_operand(
        destination,
        at,
        AccessOccurrence::Always,
        accesses,
        references,
    );
    for operand in &instruction.operands()[1..] {
        read_operand(operand, at, AccessOccurrence::Always, accesses, references);
    }
    let Some(occurrence) = shift_occurrence(instruction) else {
        return;
    };
    write_operand(destination, at, occurrence, accesses, references);
    if matches!(
        operation,
        ShiftOperation::RotateThroughCarryLeft | ShiftOperation::RotateThroughCarryRight
    ) {
        read_flag(accesses, Flag::Carry, occurrence);
    }
    write_shift_flags(accesses, operation, occurrence);
}

fn bit_accesses(
    instruction: &Instruction,
    operation: BitOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let [left, right] = instruction.operands() else {
        unreachable!()
    };
    if matches!(
        operation,
        BitOperation::ScanForward | BitOperation::ScanReverse
    ) {
        read_operand(right, at, AccessOccurrence::Always, accesses, references);
        // Even a zero source replaces the destination with an undefined
        // value (BSF and BSR, pp. 265–266). Only ZF has a defined result.
        write_operand(left, at, AccessOccurrence::Always, accesses, references);
        write_arithmetic_flags(accesses, AccessOccurrence::Always);
        return;
    }
    if let (Operand::Memory(base), Operand::GeneralRegister(index)) = (left, right) {
        // BT/BTC/BTR/BTS with a register offset can access either side
        // of the encoded base. Even an absolute base is not a data reference.
        address_inputs(*base, true, AccessOccurrence::Always, accesses);
        read(
            accesses,
            Location::GeneralRegister(*index),
            AccessOccurrence::Always,
        );
        let unit = Location::Memory(MemoryLocation {
            offset: OffsetAddress::BitString {
                base: base.address(),
                index: *index,
            },
            ..memory_location(*base, at)
        });
        read(accesses, unit, AccessOccurrence::Always);
        if operation != BitOperation::Test {
            write(accesses, unit, AccessOccurrence::Always);
        }
    } else {
        read_operand(left, at, AccessOccurrence::Always, accesses, references);
        read_operand(right, at, AccessOccurrence::Always, accesses, references);
        if operation != BitOperation::Test {
            write_operand(left, at, AccessOccurrence::Always, accesses, references);
        }
    }
    // The test family defines CF and leaves the other five undefined.
    write_arithmetic_flags(accesses, AccessOccurrence::Always);
}

fn descriptor_accesses(
    instruction: &Instruction,
    operation: DescriptorOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    use DescriptorOperation::*;
    match operation {
        StoreGlobalDescriptorTable | StoreInterruptDescriptorTable => {
            read(
                accesses,
                Location::Implicit(if operation == StoreGlobalDescriptorTable {
                    ImplicitState::GlobalDescriptorTable
                } else {
                    ImplicitState::InterruptDescriptorTable
                }),
                AccessOccurrence::Always,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
        }
        LoadGlobalDescriptorTable | LoadInterruptDescriptorTable => {
            read_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            write(
                accesses,
                Location::Implicit(if operation == LoadGlobalDescriptorTable {
                    ImplicitState::GlobalDescriptorTable
                } else {
                    ImplicitState::InterruptDescriptorTable
                }),
                AccessOccurrence::Always,
            );
        }
        StoreLocalDescriptorTable | StoreTaskRegister => {
            read(
                accesses,
                Location::Implicit(if operation == StoreLocalDescriptorTable {
                    ImplicitState::LocalDescriptorTable
                } else {
                    ImplicitState::TaskRegister
                }),
                AccessOccurrence::Always,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
        }
        LoadLocalDescriptorTable | LoadTaskRegister => {
            read_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            write(
                accesses,
                Location::Implicit(if operation == LoadLocalDescriptorTable {
                    ImplicitState::LocalDescriptorTable
                } else {
                    ImplicitState::TaskRegister
                }),
                AccessOccurrence::Always,
            );
        }
        LoadAccessRights | LoadSegmentLimit => {
            read_operand(
                &instruction.operands()[1],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            read(
                accesses,
                Location::Implicit(ImplicitState::DescriptorEnvironment),
                AccessOccurrence::Always,
            );
            write_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Conditional,
                accesses,
                references,
            );
            write_flag(accesses, Flag::Zero, AccessOccurrence::Always);
        }
        VerifyRead | VerifyWrite => {
            read_operand(
                &instruction.operands()[0],
                at,
                AccessOccurrence::Always,
                accesses,
                references,
            );
            read(
                accesses,
                Location::Implicit(ImplicitState::DescriptorEnvironment),
                AccessOccurrence::Always,
            );
            write_flag(accesses, Flag::Zero, AccessOccurrence::Always);
        }
    }
}

fn read_operand(
    operand: &Operand,
    at: AnalysisPoint,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match operand {
        Operand::GeneralRegister(register) => {
            read(accesses, Location::GeneralRegister(*register), occurrence)
        }
        Operand::SegmentRegister(register) => {
            read(accesses, Location::SegmentRegister(*register), occurrence)
        }
        Operand::ControlRegister(register) => {
            read(accesses, Location::ControlRegister(*register), occurrence)
        }
        Operand::DebugRegister(register) => {
            read(accesses, Location::DebugRegister(*register), occurrence)
        }
        Operand::TestRegister(register) => {
            read(accesses, Location::TestRegister(*register), occurrence)
        }
        Operand::CoprocessorRegister(_) => {}
        Operand::Memory(memory) => memory_access(
            *memory,
            at,
            AccessKind::Read,
            occurrence,
            accesses,
            references,
        ),
        Operand::Immediate(_) | Operand::Relative(_) | Operand::FarPointer(_) => {}
    }
}

fn write_operand(
    operand: &Operand,
    at: AnalysisPoint,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match operand {
        Operand::GeneralRegister(register) => {
            write(accesses, Location::GeneralRegister(*register), occurrence)
        }
        Operand::SegmentRegister(register) => {
            write(accesses, Location::SegmentRegister(*register), occurrence)
        }
        Operand::ControlRegister(register) => {
            write(accesses, Location::ControlRegister(*register), occurrence)
        }
        Operand::DebugRegister(register) => {
            write(accesses, Location::DebugRegister(*register), occurrence)
        }
        Operand::TestRegister(register) => {
            write(accesses, Location::TestRegister(*register), occurrence)
        }
        Operand::CoprocessorRegister(_) => {}
        Operand::Memory(memory) => memory_access(
            *memory,
            at,
            AccessKind::Write,
            occurrence,
            accesses,
            references,
        ),
        Operand::Immediate(_) | Operand::Relative(_) | Operand::FarPointer(_) => {}
    }
}

fn read_write_operand(
    operand: &Operand,
    at: AnalysisPoint,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    read_operand(operand, at, occurrence, accesses, references);
    write_operand(operand, at, occurrence, accesses, references);
}

fn memory_access(
    memory: MemoryOperand,
    at: AnalysisPoint,
    kind: AccessKind,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    address_inputs(memory, true, occurrence, accesses);
    access(
        accesses,
        Location::Memory(memory_location(memory, at)),
        kind,
        occurrence,
    );
    add_direct_reference(
        memory,
        at,
        match kind {
            AccessKind::Read => ReferenceKind::Read,
            AccessKind::Write => ReferenceKind::Write,
        },
        occurrence,
        references,
    );
}

fn memory_location(memory: MemoryOperand, at: AnalysisPoint) -> MemoryLocation {
    let segment = memory
        .segment()
        .unwrap_or_else(|| default_segment(memory.address()));
    MemoryLocation {
        segment: segment_selection(segment, at),
        offset: OffsetAddress::Effective(memory.address()),
        extent: MemoryExtent::Operand(memory.width()),
    }
}

fn address_inputs(
    memory: MemoryOperand,
    read_segment: bool,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let segment = memory
        .segment()
        .unwrap_or_else(|| default_segment(memory.address()));
    if read_segment {
        read(accesses, Location::SegmentRegister(segment), occurrence);
    }
    match memory.address() {
        EffectiveAddress::Bits16 { base, .. } => {
            for register in address16_registers(base) {
                read(
                    accesses,
                    Location::GeneralRegister(GeneralRegister::Word(*register)),
                    occurrence,
                );
            }
        }
        EffectiveAddress::Bits32 { base, index, .. } => {
            if let Some(base) = base {
                read(
                    accesses,
                    Location::GeneralRegister(GeneralRegister::Doubleword(base)),
                    occurrence,
                );
            }
            if let Some(index) = index {
                read(
                    accesses,
                    Location::GeneralRegister(GeneralRegister::Doubleword(index.register())),
                    occurrence,
                );
            }
        }
    }
}

fn address16_registers(base: Address16Base) -> &'static [Register16] {
    use Address16Base::*;
    match base {
        BxSi => &[Register16::Bx, Register16::Si],
        BxDi => &[Register16::Bx, Register16::Di],
        BpSi => &[Register16::Bp, Register16::Si],
        BpDi => &[Register16::Bp, Register16::Di],
        Si => &[Register16::Si],
        Di => &[Register16::Di],
        Bp => &[Register16::Bp],
        Bx => &[Register16::Bx],
        Direct => &[],
    }
}

fn default_segment(address: EffectiveAddress) -> SegmentRegister {
    match address {
        EffectiveAddress::Bits16 {
            base: Address16Base::Bp | Address16Base::BpSi | Address16Base::BpDi,
            ..
        }
        | EffectiveAddress::Bits32 {
            base: Some(Register32::Ebp | Register32::Esp),
            ..
        } => SegmentRegister::Ss,
        _ => SegmentRegister::Ds,
    }
}

fn add_direct_reference(
    memory: MemoryOperand,
    at: AnalysisPoint,
    kind: ReferenceKind,
    occurrence: AccessOccurrence,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let offset = match memory.address() {
        EffectiveAddress::Bits16 {
            base: Address16Base::Direct,
            displacement: Displacement::AbsoluteWord(value),
        } => u32::from(value),
        EffectiveAddress::Bits32 {
            base: None,
            index: None,
            displacement: Displacement::AbsoluteDoubleword(value),
            ..
        } => value,
        _ => return,
    };
    add_reference(
        references,
        StaticReference {
            target: if kind == ReferenceKind::Address {
                Reference::Offset(offset)
            } else {
                Reference::Memory {
                    segment: segment_selection(
                        memory
                            .segment()
                            .unwrap_or_else(|| default_segment(memory.address())),
                        at,
                    ),
                    offset,
                    width: memory.width(),
                }
            },
            kind,
            occurrence,
        },
    );
}

fn segment_selection(segment: SegmentRegister, at: AnalysisPoint) -> SegmentSelection {
    if segment == SegmentRegister::Cs {
        SegmentSelection::CurrentCode(at.location.selector())
    } else {
        SegmentSelection::Register(segment)
    }
}

fn effective_operand_size(instruction: &Instruction) -> OperandSize {
    instruction
        .prefixes()
        .effective_operand_size(instruction.code_mode())
}

fn effective_address_size(instruction: &Instruction) -> AddressSize {
    instruction
        .prefixes()
        .effective_address_size(instruction.code_mode())
}

fn read_control_operand(
    operand: &Operand,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match operand {
        Operand::Relative(_) | Operand::FarPointer(_) => {}
        _ => read_operand(operand, at, AccessOccurrence::Always, accesses, references),
    }
}

fn is_far_control_operand(operand: &Operand) -> bool {
    match operand {
        Operand::FarPointer(_) => true,
        Operand::Memory(memory) => matches!(
            memory.width(),
            MemoryWidth::FarPointerWord | MemoryWidth::FarPointerDoubleword
        ),
        _ => false,
    }
}

fn stack_pointer(at: AnalysisPoint) -> GeneralRegister {
    match at.stack_address_size {
        AddressSize::Bits16 => GeneralRegister::Word(Register16::Sp),
        AddressSize::Bits32 => GeneralRegister::Doubleword(Register32::Esp),
    }
}

fn stack_access(
    at: AnalysisPoint,
    extent: MemoryExtent,
    kind: AccessKind,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_write_occurrence(
        accesses,
        Location::GeneralRegister(stack_pointer(at)),
        occurrence,
    );
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::Ss),
        occurrence,
    );
    let offset = match kind {
        AccessKind::Read => OffsetAddress::Stack(at.stack_address_size),
        AccessKind::Write => OffsetAddress::StackRelative {
            size: at.stack_address_size,
            displacement: -i16::from(extent.stack_bytes().expect("fixed stack transfer")),
        },
    };
    let region = MemoryLocation {
        segment: SegmentSelection::Register(SegmentRegister::Ss),
        offset,
        extent,
    };
    access(accesses, Location::Memory(region), kind, occurrence);
}

fn push_stack(
    at: AnalysisPoint,
    size: OperandSize,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    stack_access(
        at,
        MemoryExtent::Operand(size.into()),
        AccessKind::Write,
        occurrence,
        accesses,
    );
}

fn pop_stack(
    at: AnalysisPoint,
    size: OperandSize,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    stack_access(
        at,
        MemoryExtent::Operand(size.into()),
        AccessKind::Read,
        occurrence,
        accesses,
    );
}

// A far CALL or RET transfers one slot for CS and one for the return offset.
// Privilege transitions and gate-specific frames require descriptor state.
fn far_procedure_frame(
    at: AnalysisPoint,
    size: OperandSize,
    kind: AccessKind,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    stack_access(
        at,
        MemoryExtent::KnownBytes((2 * size.byte_len()) as u8),
        kind,
        AccessOccurrence::Always,
        accesses,
    );
}

fn push_all(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let size = effective_operand_size(instruction);
    for index in 0..8 {
        read(
            accesses,
            Location::GeneralRegister(register_for_size(index, size)),
            AccessOccurrence::Always,
        );
    }
    stack_access(
        at,
        MemoryExtent::KnownBytes((8 * size.byte_len()) as u8),
        AccessKind::Write,
        AccessOccurrence::Always,
        accesses,
    );
}

fn pop_all(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let size = effective_operand_size(instruction);
    stack_access(
        at,
        MemoryExtent::KnownBytes((8 * size.byte_len()) as u8),
        AccessKind::Read,
        AccessOccurrence::Always,
        accesses,
    );
    for index in [0, 1, 2, 3, 5, 6, 7] {
        write(
            accesses,
            Location::GeneralRegister(register_for_size(index, size)),
            AccessOccurrence::Always,
        );
    }
}

fn register_for_size(index: u8, size: OperandSize) -> GeneralRegister {
    match size {
        OperandSize::Byte => GeneralRegister::Byte(Register8::from_index(index).unwrap()),
        OperandSize::Word => GeneralRegister::Word(Register16::from_index(index).unwrap()),
        OperandSize::Doubleword => {
            GeneralRegister::Doubleword(Register32::from_index(index).unwrap())
        }
    }
}

fn operand_width(operand: &Operand) -> OperandSize {
    match operand {
        Operand::GeneralRegister(register) => register.size(),
        Operand::Memory(memory) => match memory.width() {
            MemoryWidth::Byte => OperandSize::Byte,
            MemoryWidth::Word => OperandSize::Word,
            MemoryWidth::Doubleword => OperandSize::Doubleword,
            _ => OperandSize::Word,
        },
        _ => OperandSize::Word,
    }
}

fn implicit_multiply(size: OperandSize, accesses: &mut Vec<LocationAccess<Location>>) {
    read(
        accesses,
        Location::GeneralRegister(register_for_size(0, size)),
        AccessOccurrence::Always,
    );
    match size {
        OperandSize::Byte => write(
            accesses,
            Location::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
            AccessOccurrence::Always,
        ),
        OperandSize::Word | OperandSize::Doubleword => {
            write(
                accesses,
                Location::GeneralRegister(register_for_size(0, size)),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::GeneralRegister(register_for_size(2, size)),
                AccessOccurrence::Always,
            );
        }
    }
}

fn implicit_divide(size: OperandSize, accesses: &mut Vec<LocationAccess<Location>>) {
    match size {
        OperandSize::Byte => {
            read(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
                AccessOccurrence::Conditional,
            );
        }
        OperandSize::Word | OperandSize::Doubleword => {
            for index in [0, 2] {
                read(
                    accesses,
                    Location::GeneralRegister(register_for_size(index, size)),
                    AccessOccurrence::Always,
                );
                write(
                    accesses,
                    Location::GeneralRegister(register_for_size(index, size)),
                    AccessOccurrence::Conditional,
                );
            }
        }
    }
}

fn shift_occurrence(instruction: &Instruction) -> Option<AccessOccurrence> {
    match instruction.operands().last() {
        Some(Operand::Immediate(Immediate::Byte(value))) if *value & 0x1f == 0 => None,
        Some(Operand::GeneralRegister(GeneralRegister::Byte(Register8::Cl))) => {
            Some(AccessOccurrence::Conditional)
        }
        _ => Some(AccessOccurrence::Always),
    }
}

fn loop_accesses(
    instruction: &Instruction,
    condition: crate::LoopCondition,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_counter(instruction, accesses, AccessOccurrence::Always);
    write_counter(instruction, accesses, AccessOccurrence::Always);
    if condition != crate::LoopCondition::Always {
        read_flag(accesses, Flag::Zero, AccessOccurrence::Always);
    }
}

fn counter_register(instruction: &Instruction) -> GeneralRegister {
    match effective_address_size(instruction) {
        AddressSize::Bits16 => GeneralRegister::Word(Register16::Cx),
        AddressSize::Bits32 => GeneralRegister::Doubleword(Register32::Ecx),
    }
}

fn read_counter(
    instruction: &Instruction,
    accesses: &mut Vec<LocationAccess<Location>>,
    occurrence: AccessOccurrence,
) {
    read(
        accesses,
        Location::GeneralRegister(counter_register(instruction)),
        occurrence,
    );
}

fn write_counter(
    instruction: &Instruction,
    accesses: &mut Vec<LocationAccess<Location>>,
    occurrence: AccessOccurrence,
) {
    write(
        accesses,
        Location::GeneralRegister(counter_register(instruction)),
        occurrence,
    );
}

fn frame_source(base: AddressSize, displacement: i8, byte_len: u8) -> Location {
    let displacement = Displacement::Byte(displacement);
    let address = match base {
        AddressSize::Bits16 => EffectiveAddress::Bits16 {
            base: Address16Base::Bp,
            displacement,
        },
        AddressSize::Bits32 => EffectiveAddress::Bits32 {
            base: Some(Register32::Ebp),
            index: None,
            displacement,
            uses_sib: false,
        },
    };
    Location::Memory(MemoryLocation {
        segment: SegmentSelection::Register(SegmentRegister::Ss),
        offset: OffsetAddress::Effective(address),
        extent: MemoryExtent::KnownBytes(byte_len),
    })
}

fn enter_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    // 80386 PRM, ENTER. The operand size selects the parent frame pointer.
    // SS.B independently selects the stack used for all pushes.
    let size = effective_operand_size(instruction);
    let width = size.byte_len() as u8;
    let level = immediate_byte(instruction).expect("ENTER has a nesting level") & 31;
    read_write(
        accesses,
        Location::GeneralRegister(register_for_size(5, size)),
    );
    stack_access(
        at,
        MemoryExtent::KnownBytes(width * (level + 1)),
        AccessKind::Write,
        AccessOccurrence::Always,
        accesses,
    );
    if level > 1 {
        let base = match size {
            OperandSize::Word => AddressSize::Bits16,
            OperandSize::Doubleword => AddressSize::Bits32,
            OperandSize::Byte => unreachable!("ENTER has no byte form"),
        };
        // Up to 30 parent slots occupy [BP - bytes, BP).
        let bytes = width * (level - 1);
        read(
            accesses,
            frame_source(base, -(bytes as i8), bytes),
            AccessOccurrence::Always,
        );
    }
}

fn leave_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    // LEAVE assigns SP/ESP from BP/EBP before doing the operand-sized pop.
    let source = match at.stack_address_size {
        AddressSize::Bits16 => GeneralRegister::Word(Register16::Bp),
        AddressSize::Bits32 => GeneralRegister::Doubleword(Register32::Ebp),
    };
    let size = effective_operand_size(instruction);
    read(
        accesses,
        Location::GeneralRegister(source),
        AccessOccurrence::Always,
    );
    read(
        accesses,
        Location::SegmentRegister(SegmentRegister::Ss),
        AccessOccurrence::Always,
    );
    read(
        accesses,
        frame_source(at.stack_address_size, 0, size.byte_len() as u8),
        AccessOccurrence::Always,
    );
    write(
        accesses,
        Location::GeneralRegister(stack_pointer(at)),
        AccessOccurrence::Always,
    );
    write(
        accesses,
        Location::GeneralRegister(register_for_size(5, size)),
        AccessOccurrence::Always,
    );
}

fn interrupt_vector(instruction: &Instruction) -> u8 {
    immediate_byte(instruction).unwrap_or(3)
}

fn immediate_byte(instruction: &Instruction) -> Option<u8> {
    instruction
        .operands()
        .iter()
        .find_map(|operand| match operand {
            Operand::Immediate(Immediate::Byte(value)) => Some(*value),
            _ => None,
        })
}

fn push_interrupt_frame(
    instruction: &Instruction,
    at: AnalysisPoint,
    occurrence: AccessOccurrence,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let size = effective_operand_size(instruction);
    stack_access(
        at,
        MemoryExtent::KnownBytes((size.byte_len() * 3) as u8),
        AccessKind::Write,
        occurrence,
        accesses,
    );
}

fn port_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    let operation = instruction.operation();
    let operands = instruction.operands();
    let (data, port) = if operation == Operation::Input {
        (&operands[0], &operands[1])
    } else {
        (&operands[1], &operands[0])
    };
    let byte_len = operand_width(data).byte_len() as u8;
    let port = match port {
        Operand::Immediate(Immediate::Byte(port)) => {
            add_reference(
                references,
                StaticReference {
                    target: Reference::Port {
                        port: *port,
                        byte_len,
                    },
                    kind: if operation == Operation::Input {
                        ReferenceKind::Read
                    } else {
                        ReferenceKind::Write
                    },
                    occurrence: AccessOccurrence::Always,
                },
            );
            PortLocation::Immediate(*port)
        }
        Operand::GeneralRegister(GeneralRegister::Word(Register16::Dx)) => {
            read(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Dx)),
                AccessOccurrence::Always,
            );
            PortLocation::DataRegister
        }
        _ => unreachable!(),
    };
    let location = Location::Port { port, byte_len };
    if operation == Operation::Input {
        read(accesses, location, AccessOccurrence::Always);
        write_operand(data, at, AccessOccurrence::Always, accesses, references);
    } else {
        read_operand(data, at, AccessOccurrence::Always, accesses, references);
        write(accesses, location, AccessOccurrence::Always);
    }
}

fn string_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    operation: StringOperation,
    width: OperandSize,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let address_size = effective_address_size(instruction);
    // REPE and REPNE test ZF only after CMPS or SCAS has produced it.
    let occurrence = if instruction
        .prefixes()
        .as_slice()
        .iter()
        .any(|prefix| matches!(prefix, Prefix::Repeat | Prefix::RepeatNotEqual))
    {
        read_counter(instruction, accesses, AccessOccurrence::Always);
        write_counter(instruction, accesses, AccessOccurrence::Conditional);
        AccessOccurrence::Conditional
    } else {
        AccessOccurrence::Always
    };
    read_flag(accesses, Flag::Direction, occurrence);
    let source_segment = instruction
        .prefixes()
        .effective_segment()
        .unwrap_or(SegmentRegister::Ds);
    let source = Location::Memory(MemoryLocation {
        segment: segment_selection(source_segment, at),
        offset: OffsetAddress::StringSource(address_size),
        extent: MemoryExtent::Operand(MemoryWidth::from(width)),
    });
    let destination = Location::Memory(MemoryLocation {
        segment: SegmentSelection::Register(SegmentRegister::Es),
        offset: OffsetAddress::StringDestination(address_size),
        extent: MemoryExtent::Operand(MemoryWidth::from(width)),
    });
    let source_index = string_index(address_size, true);
    let destination_index = string_index(address_size, false);
    let accumulator = register_for_size(0, width);
    if matches!(
        operation,
        StringOperation::Move
            | StringOperation::Compare
            | StringOperation::Load
            | StringOperation::Output
    ) {
        read(
            accesses,
            Location::SegmentRegister(source_segment),
            occurrence,
        );
    }
    if matches!(
        operation,
        StringOperation::Move
            | StringOperation::Compare
            | StringOperation::Store
            | StringOperation::Scan
            | StringOperation::Input
    ) {
        read(
            accesses,
            Location::SegmentRegister(SegmentRegister::Es),
            occurrence,
        );
    }
    match operation {
        StringOperation::Move => {
            read(accesses, source, occurrence);
            write(accesses, destination, occurrence);
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(source_index),
                occurrence,
            );
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(destination_index),
                occurrence,
            );
        }
        StringOperation::Compare => {
            read(accesses, source, occurrence);
            read(accesses, destination, occurrence);
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(source_index),
                occurrence,
            );
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(destination_index),
                occurrence,
            );
            write_arithmetic_flags(accesses, occurrence);
        }
        StringOperation::Store => {
            read(accesses, Location::GeneralRegister(accumulator), occurrence);
            write(accesses, destination, occurrence);
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(destination_index),
                occurrence,
            );
        }
        StringOperation::Load => {
            read(accesses, source, occurrence);
            write(accesses, Location::GeneralRegister(accumulator), occurrence);
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(source_index),
                occurrence,
            );
        }
        StringOperation::Scan => {
            read(accesses, Location::GeneralRegister(accumulator), occurrence);
            read(accesses, destination, occurrence);
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(destination_index),
                occurrence,
            );
            write_arithmetic_flags(accesses, occurrence);
        }
        StringOperation::Input => {
            read(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Dx)),
                occurrence,
            );
            read(
                accesses,
                Location::Port {
                    port: PortLocation::DataRegister,
                    byte_len: width.byte_len() as u8,
                },
                occurrence,
            );
            write(accesses, destination, occurrence);
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(destination_index),
                occurrence,
            );
        }
        StringOperation::Output => {
            read(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Dx)),
                occurrence,
            );
            read(accesses, source, occurrence);
            write(
                accesses,
                Location::Port {
                    port: PortLocation::DataRegister,
                    byte_len: width.byte_len() as u8,
                },
                occurrence,
            );
            read_write_occurrence(
                accesses,
                Location::GeneralRegister(source_index),
                occurrence,
            );
        }
    }
}

fn string_index(size: AddressSize, source: bool) -> GeneralRegister {
    match (size, source) {
        (AddressSize::Bits16, true) => GeneralRegister::Word(Register16::Si),
        (AddressSize::Bits16, false) => GeneralRegister::Word(Register16::Di),
        (AddressSize::Bits32, true) => GeneralRegister::Doubleword(Register32::Esi),
        (AddressSize::Bits32, false) => GeneralRegister::Doubleword(Register32::Edi),
    }
}

fn convert_accumulator(instruction: &Instruction, accesses: &mut Vec<LocationAccess<Location>>) {
    match effective_operand_size(instruction) {
        OperandSize::Word => {
            read(
                accesses,
                Location::GeneralRegister(GeneralRegister::Byte(Register8::Al)),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
                AccessOccurrence::Always,
            );
        }
        OperandSize::Doubleword => {
            read(
                accesses,
                Location::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
                AccessOccurrence::Always,
            );
            write(
                accesses,
                Location::GeneralRegister(GeneralRegister::Doubleword(Register32::Eax)),
                AccessOccurrence::Always,
            );
        }
        OperandSize::Byte => unreachable!(),
    }
}

fn convert_data_register(instruction: &Instruction, accesses: &mut Vec<LocationAccess<Location>>) {
    let size = effective_operand_size(instruction);
    read(
        accesses,
        Location::GeneralRegister(register_for_size(0, size)),
        AccessOccurrence::Always,
    );
    write(
        accesses,
        Location::GeneralRegister(register_for_size(2, size)),
        AccessOccurrence::Always,
    );
}

fn decimal_adjust(accesses: &mut Vec<LocationAccess<Location>>) {
    read_write(
        accesses,
        Location::GeneralRegister(GeneralRegister::Byte(Register8::Al)),
    );
    read_flag(accesses, Flag::AuxiliaryCarry, AccessOccurrence::Always);
    read_flag(accesses, Flag::Carry, AccessOccurrence::Always);
    write_arithmetic_flags(accesses, AccessOccurrence::Always);
}

fn ascii_adjust(accesses: &mut Vec<LocationAccess<Location>>) {
    read_write(
        accesses,
        Location::GeneralRegister(GeneralRegister::Byte(Register8::Al)),
    );
    read_write_occurrence(
        accesses,
        Location::GeneralRegister(GeneralRegister::Byte(Register8::Ah)),
        AccessOccurrence::Conditional,
    );
    read_flag(accesses, Flag::AuxiliaryCarry, AccessOccurrence::Always);
    write_arithmetic_flags(accesses, AccessOccurrence::Always);
}

fn translate_accesses(
    instruction: &Instruction,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    let segment = instruction
        .prefixes()
        .effective_segment()
        .unwrap_or(SegmentRegister::Ds);
    let (base, offset) = match effective_address_size(instruction) {
        AddressSize::Bits16 => (
            GeneralRegister::Word(Register16::Bx),
            OffsetAddress::Translate,
        ),
        AddressSize::Bits32 => (
            GeneralRegister::Doubleword(Register32::Ebx),
            OffsetAddress::Translate32,
        ),
    };
    for register in [base, GeneralRegister::Byte(Register8::Al)] {
        read(
            accesses,
            Location::GeneralRegister(register),
            AccessOccurrence::Always,
        );
    }
    read(
        accesses,
        Location::SegmentRegister(segment),
        AccessOccurrence::Always,
    );
    read(
        accesses,
        Location::Memory(MemoryLocation {
            segment: segment_selection(segment, at),
            offset,
            extent: MemoryExtent::Operand(MemoryWidth::Byte),
        }),
        AccessOccurrence::Always,
    );
    write(
        accesses,
        Location::GeneralRegister(GeneralRegister::Byte(Register8::Al)),
        AccessOccurrence::Always,
    );
}

fn store_ah_into_flags(accesses: &mut Vec<LocationAccess<Location>>) {
    read(
        accesses,
        Location::GeneralRegister(GeneralRegister::Byte(Register8::Ah)),
        AccessOccurrence::Always,
    );
    for flag in [
        Flag::Sign,
        Flag::Zero,
        Flag::AuxiliaryCarry,
        Flag::Parity,
        Flag::Carry,
    ] {
        write_flag(accesses, flag, AccessOccurrence::Always);
    }
}

fn load_flags_into_ah(accesses: &mut Vec<LocationAccess<Location>>) {
    for flag in [
        Flag::Sign,
        Flag::Zero,
        Flag::AuxiliaryCarry,
        Flag::Parity,
        Flag::Carry,
    ] {
        read_flag(accesses, flag, AccessOccurrence::Always);
    }
    write(
        accesses,
        Location::GeneralRegister(GeneralRegister::Byte(Register8::Ah)),
        AccessOccurrence::Always,
    );
}

fn coprocessor_accesses(
    instruction: &Instruction,
    operation: CoprocessorOperation,
    at: AnalysisPoint,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    read_write(accesses, Location::Implicit(ImplicitState::Coprocessor));
    let operand = &instruction.operands()[0];
    if let Operand::Memory(_) = operand {
        if coprocessor_memory_writes(operation) {
            write_operand(operand, at, AccessOccurrence::Always, accesses, references);
        } else {
            read_operand(operand, at, AccessOccurrence::Always, accesses, references);
        }
    } else {
        read_write_operand(operand, at, AccessOccurrence::Always, accesses, references);
    }
}

fn coprocessor_memory_writes(operation: CoprocessorOperation) -> bool {
    matches!(
        operation.selector(),
        10 | 11 | 14 | 15 | 26 | 27 | 30 | 31 | 42 | 43 | 46 | 47 | 58 | 59 | 62 | 63
    )
}

fn read_condition(
    accesses: &mut Vec<LocationAccess<Location>>,
    condition: Condition,
    occurrence: AccessOccurrence,
) {
    use Condition::*;
    let flags: &[Flag] = match condition {
        Overflow | NotOverflow => &[Flag::Overflow],
        Below | NotBelow => &[Flag::Carry],
        Equal | NotEqual => &[Flag::Zero],
        BelowOrEqual | Above => &[Flag::Carry, Flag::Zero],
        Sign | NotSign => &[Flag::Sign],
        Parity | NotParity => &[Flag::Parity],
        Less | GreaterOrEqual => &[Flag::Sign, Flag::Overflow],
        LessOrEqual | Greater => &[Flag::Zero, Flag::Sign, Flag::Overflow],
    };
    for flag in flags {
        read_flag(accesses, *flag, occurrence);
    }
}

// PRM Appendix C. Both modified and undefined results invalidate old
// values. These accesses do not assign a value to an undefined flag.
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

fn write_shift_flags(
    accesses: &mut Vec<LocationAccess<Location>>,
    operation: ShiftOperation,
    occurrence: AccessOccurrence,
) {
    let flags: &[Flag] = if matches!(
        operation,
        ShiftOperation::RotateLeft
            | ShiftOperation::RotateRight
            | ShiftOperation::RotateThroughCarryLeft
            | ShiftOperation::RotateThroughCarryRight
    ) {
        &[Flag::Carry, Flag::Overflow]
    } else {
        &[
            Flag::Carry,
            Flag::Parity,
            Flag::AuxiliaryCarry,
            Flag::Zero,
            Flag::Sign,
            Flag::Overflow,
        ]
    };
    for flag in flags {
        write_flag(accesses, *flag, occurrence);
    }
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

fn read_write_flag(
    accesses: &mut Vec<LocationAccess<Location>>,
    flag: Flag,
    occurrence: AccessOccurrence,
) {
    read_flag(accesses, flag, occurrence);
    write_flag(accesses, flag, occurrence);
}

fn read_write(accesses: &mut Vec<LocationAccess<Location>>, location: Location) {
    read(accesses, location, AccessOccurrence::Always);
    write(accesses, location, AccessOccurrence::Always);
}

fn read_write_occurrence(
    accesses: &mut Vec<LocationAccess<Location>>,
    location: Location,
    occurrence: AccessOccurrence,
) {
    read(accesses, location, occurrence);
    write(accesses, location, occurrence);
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
    // A later guarded use cannot weaken an unconditional use of the same
    // storage view (e.g. an RMW address, or INTO testing OF before saving it).
    if let Some(old) = accesses
        .iter_mut()
        .find(|a| a.location == location && a.kind == kind)
    {
        if occurrence == AccessOccurrence::Always {
            old.occurrence = occurrence;
        }
    } else {
        accesses.push(LocationAccess {
            location,
            kind,
            occurrence,
        });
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
    if left == right {
        return Same;
    }
    match (left, right) {
        (Location::GeneralRegister(left), Location::GeneralRegister(right)) => {
            if register_views_overlap(*left, *right) {
                Overlapping
            } else {
                Disjoint
            }
        }
        (Location::Flags, Location::Flag(_) | Location::IoPrivilegeLevel)
        | (Location::Flag(_) | Location::IoPrivilegeLevel, Location::Flags) => Overlapping,
        (
            Location::Port {
                port: PortLocation::Immediate(left),
                byte_len: left_len,
            },
            Location::Port {
                port: PortLocation::Immediate(right),
                byte_len: right_len,
            },
        ) => {
            if byte_ranges_overlap(*left, *left_len, *right, *right_len) {
                Overlapping
            } else {
                Disjoint
            }
        }
        (Location::Port { .. }, Location::Port { .. }) => Unknown,
        (Location::Memory(left), Location::Memory(right)) => {
            if left.segment != right.segment {
                Unknown
            } else if let (Some(a), Some(b)) = (stack_region(left), stack_region(right)) {
                stack_relation(a, b)
            } else if left.offset == right.offset {
                Overlapping
            } else {
                Unknown
            }
        }
        _ => Disjoint,
    }
}

fn stack_region(m: &MemoryLocation) -> Option<(AddressSize, i16, u8)> {
    let (size, d) = match m.offset {
        OffsetAddress::Stack(size) => (size, 0),
        OffsetAddress::StackRelative { size, displacement } => (size, displacement),
        _ => return None,
    };
    Some((size, d, m.extent.stack_bytes()?))
}

fn stack_relation(
    (sa, a, n): (AddressSize, i16, u8),
    (sb, b, m): (AddressSize, i16, u8),
) -> StorageRelation {
    use StorageRelation::*;
    if sa != sb {
        return Unknown;
    }
    // Both ranges have the same unknown base. Subtract it modulo
    // the SS-selected pointer width, then test both possible starts.
    let distance = |x: i16, y: i16| match sa {
        AddressSize::Bits16 => u32::from(x.wrapping_sub(y) as u16),
        AddressSize::Bits32 => (i32::from(x) - i32::from(y)) as u32,
    };
    if a == b && n == m {
        Same
    } else if distance(a, b) < u32::from(m) || distance(b, a) < u32::from(n) {
        Overlapping
    } else {
        Disjoint
    }
}

fn register_views_overlap(left: GeneralRegister, right: GeneralRegister) -> bool {
    let (left_parent, left_start, left_len) = register_span(left);
    let (right_parent, right_start, right_len) = register_span(right);
    left_parent == right_parent && byte_ranges_overlap(left_start, left_len, right_start, right_len)
}

fn byte_ranges_overlap(left: u8, left_len: u8, right: u8, right_len: u8) -> bool {
    // Immediate port numbers are zero-extended before adding the transfer width.
    let (left, right) = (u16::from(left), u16::from(right));
    left < right + u16::from(right_len) && right < left + u16::from(left_len)
}

fn register_span(register: GeneralRegister) -> (u8, u8, u8) {
    match register {
        GeneralRegister::Byte(register) => {
            let index = register.index();
            if index < 4 {
                (index, 0, 1)
            } else {
                (index - 4, 1, 1)
            }
        }
        GeneralRegister::Word(register) => (register.index(), 0, 2),
        GeneralRegister::Doubleword(register) => (register.index(), 0, 4),
    }
}
