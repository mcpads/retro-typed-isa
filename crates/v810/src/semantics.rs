//! Complete static meaning for the NEC V810 profile.

use typed_isa_core::{
    AccessKind, AccessOccurrence, ByteSelection, ControlAction, ControlBoundary, ControlTarget,
    LocationAccess, ReferenceKind, RelativeBytes, StaticReference, StorageRelation,
};

use crate::{
    BitStringOperation, CodeLocation, Condition, FloatingOperation, Instruction, MemoryOperation,
    Register, RegisterOperation, SystemRegister,
};

/// Runtime-derived V810 control destination described statically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndirectTarget {
    /// Destination read from a general register by JMP, with bit zero cleared.
    Register(Register),
    /// Destination restored by RETI according to the exception-level state.
    ExceptionReturn,
}

/// V810 synchronous boundary or wait kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// Encoded software trap.
    Trap(u8),
    /// DIV or DIVU has a statically zero divisor.
    ZeroDivision,
    /// DIVF.S has a zero divisor. The dividend selects FRO, FIV or FZD.
    FloatingDivision,
    /// HALT wait state.
    Halt,
}

/// Individually meaningful V810 program-status-word storage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PswField {
    /// Zero flag Z.
    Zero,
    /// Sign flag S.
    Sign,
    /// Overflow flag OV.
    Overflow,
    /// Carry flag CY.
    Carry,
    /// Floating reserved-operand flag FRO.
    FloatingReservedOperand,
    /// Floating invalid-operation flag FIV.
    FloatingInvalidOperation,
    /// Floating divide-by-zero flag FZD.
    FloatingDivideByZero,
    /// Floating overflow flag FOV.
    FloatingOverflow,
    /// Floating underflow flag FUD.
    FloatingUnderflow,
    /// Floating precision-degradation flag FPR.
    FloatingPrecision,
    /// Interrupt-disable flag ID.
    InterruptDisable,
    /// Address-trap enable flag AE.
    AddressTrapEnable,
    /// Exception-pending flag EP.
    ExceptionPending,
    /// NMI or duplexed-exception-pending flag NP.
    DuplexedExceptionPending,
    /// Maskable interrupt level I3..I0 (bits 19..16).
    InterruptLevel,
}

/// V810 memory or I/O address space.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AddressSpace {
    /// Ordinary memory space.
    Memory,
    /// Distinct input/output space.
    Io,
}

/// Symbolic V810 data location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MemoryLocation {
    /// Address space selected by the instruction.
    pub space: AddressSpace,
    /// Base general register.
    pub base: Register,
    /// Signed byte displacement.
    pub displacement: i16,
    /// Access width in bytes.
    pub byte_len: u8,
}

/// Implicit bit-string source or destination memory stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BitStringMemory {
    /// Stream addressed by R30 with bit offset R27.
    Source,
    /// Stream addressed by R29 with bit offset R26.
    Destination,
}

/// Architectural V810 storage location.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Location {
    /// General-register storage. R0 may be read but is never reported written.
    Register(Register),
    /// Whole architecturally implemented system register.
    SystemRegister(SystemRegister),
    /// Individually meaningful view into PSW storage.
    Psw(PswField),
    /// Explicit memory or I/O transfer location.
    Memory(MemoryLocation),
    /// Implicit bit-string memory stream.
    BitStringMemory(BitStringMemory),
    /// Internal instruction data and tags affected by CHCW dump, restore or clear.
    InstructionCache,
    /// Memory occupied by a CHCW dump or restore (NEC U10082E Fig. 7-2).
    /// The incoming register value masked with 0xffff_ff00 selects the
    /// first byte. The 1,024 data bytes precede 512 bytes of tag entries.
    CacheImage(Register),
}

/// Statically resolved non-control V810 address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reference {
    /// Bytes read or written at an address known without register values.
    Memory {
        /// Address space selected by the instruction.
        space: AddressSpace,
        /// First referenced byte after the instruction's alignment mask.
        address: u32,
        /// Referenced width in bytes.
        byte_len: u8,
    },
    /// Address value formed without claiming a memory access or extent.
    Address {
        /// Address space containing the formed address.
        space: AddressSpace,
        /// Formed address value.
        address: u32,
    },
}

/// Exception-level bits of the PSW on entry to an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExceptionState {
    /// Exception pending (PSW bit 14).
    pub ep: bool,
    /// NMI or duplexed exception pending (PSW bit 15). Takes priority over EP.
    pub np: bool,
}

/// Structural failure to form sound V810 static facts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SemanticError {
    /// The instruction location is not halfword aligned.
    #[error("V810 instruction location {location:#010x} is not halfword aligned")]
    UnalignedLocation {
        /// Rejected instruction location.
        location: CodeLocation,
    },
    /// No V810 encoding exists for the supplied operands.
    #[error(transparent)]
    Encoding(#[from] crate::EncodeError),
}

/// Shared control-flow result specialized with V810 vocabulary.
pub type ControlFlow = typed_isa_core::ControlFlow<CodeLocation, IndirectTarget, Boundary>;

/// Shared instruction-semantics result specialized with V810 vocabulary.
pub type InstructionSemantics = typed_isa_core::InstructionSemantics<
    CodeLocation,
    IndirectTarget,
    Boundary,
    Location,
    Reference,
>;

pub(crate) fn semantics(
    instruction: &Instruction,
    at: CodeLocation,
    state: Option<ExceptionState>,
) -> Result<InstructionSemantics, SemanticError> {
    if at & 1 != 0 {
        return Err(SemanticError::UnalignedLocation { location: at });
    }
    crate::encode_halfwords(instruction)?;
    let next = at.wrapping_add(instruction.encoded_len() as u32);
    let mut accesses = Vec::new();
    let mut references = Vec::new();
    let control_flow = match *instruction {
        Instruction::Register {
            operation: RegisterOperation::Divide | RegisterOperation::DivideUnsigned,
            source: Register::ZERO,
            destination,
        } => {
            read_register(&mut accesses, Register::ZERO);
            read_register(&mut accesses, destination);
            add_trap_accesses(&mut accesses, state);
            exception_flow(Boundary::ZeroDivision, 0xffff_ff80, at, at, state)
        }
        Instruction::Floating {
            operation: FloatingOperation::Divide,
            source: Register::ZERO,
            destination,
        } => {
            read_register(&mut accesses, Register::ZERO);
            read_register(&mut accesses, destination);
            floating_division_fault(&mut accesses, destination);
            add_trap_accesses(&mut accesses, state);
            exception_flow(Boundary::FloatingDivision, 0xffff_ff60, at, at, state)
        }
        _ => {
            add_instruction_accesses(instruction, state, &mut accesses, &mut references);
            control_flow(instruction, at, next, state)
        }
    };
    Ok(InstructionSemantics {
        control_flow,
        location_accesses: accesses,
        static_references: references,
    })
}

fn control_flow(
    instruction: &Instruction,
    at: u32,
    next: u32,
    state: Option<ExceptionState>,
) -> ControlFlow {
    match *instruction {
        Instruction::JumpRegister(register) => ControlFlow {
            action: ControlAction::Transfer {
                target: if register == Register::ZERO {
                    ControlTarget::Direct(0)
                } else {
                    ControlTarget::Indirect(IndirectTarget::Register(register))
                },
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Branch {
            condition,
            displacement,
        } => ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(at.wrapping_add_signed(i32::from(displacement))),
            },
            fallthrough: (condition != Condition::Always).then_some(next),
            delay_slot: None,
        },
        Instruction::JumpRelative(displacement) => ControlFlow {
            action: ControlAction::Transfer {
                target: ControlTarget::Direct(at.wrapping_add_signed(displacement)),
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::JumpAndLink(displacement) => ControlFlow {
            action: ControlAction::LinkedTransfer {
                target: ControlTarget::Direct(at.wrapping_add_signed(displacement)),
                return_site: next,
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Trap(vector) => exception_flow(
            Boundary::Trap(vector),
            0xffff_ffa0 + u32::from(vector & 0x10),
            at,
            next,
            state,
        ),
        Instruction::ReturnFromInterrupt => ControlFlow {
            action: ControlAction::ExceptionReturn {
                target: IndirectTarget::ExceptionReturn,
            },
            fallthrough: None,
            delay_slot: None,
        },
        Instruction::Halt => ControlFlow {
            action: ControlAction::Boundary(ControlBoundary::Wait {
                kind: Boundary::Halt,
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

fn add_instruction_accesses(
    instruction: &Instruction,
    state: Option<ExceptionState>,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    match *instruction {
        Instruction::Register {
            operation,
            source,
            destination,
        } => add_register_operation(operation, source, destination, accesses),
        Instruction::JumpRegister(register) => read_register(accesses, register),
        Instruction::Immediate {
            operation,
            destination,
            ..
        } => {
            if operation != crate::ImmediateOperation::Move {
                read_register(accesses, destination);
            }
            if operation != crate::ImmediateOperation::Compare {
                write_register(accesses, destination);
            }
            if operation != crate::ImmediateOperation::Move {
                write_integer_flags(accesses);
            }
        }
        Instruction::ShiftImmediate { destination, .. } => {
            read_register(accesses, destination);
            write_register(accesses, destination);
            write_integer_flags(accesses);
        }
        Instruction::SetFlag {
            condition,
            destination,
        }
        | Instruction::SetFlagWithBit4 {
            condition,
            destination,
        } => {
            read_condition(accesses, condition);
            write_register(accesses, destination);
        }
        Instruction::Trap(_) => add_trap_accesses(accesses, state),
        Instruction::ReturnFromInterrupt => {
            read_psw(accesses, PswField::DuplexedExceptionPending);
            exception_frame(accesses, AccessKind::Read, state.map(|s| s.np));
            write_system(accesses, SystemRegister::Psw);
        }
        Instruction::Halt => read_psw(accesses, PswField::InterruptDisable),
        Instruction::LoadSystemRegister {
            source,
            destination,
        } => {
            read_register(accesses, source);
            write_system(accesses, destination);
            // §2.2.7. R0 disables the cache. Another source could request
            // a dump (ICD), restore (ICR) or clear (ICC). The transfer
            // directions are alternatives and their addresses are symbolic.
            if destination == SystemRegister::Chcw && source != Register::ZERO {
                for location in [Location::InstructionCache, Location::CacheImage(source)] {
                    for kind in [AccessKind::Read, AccessKind::Write] {
                        access(accesses, location, kind, AccessOccurrence::Conditional);
                    }
                }
            }
        }
        Instruction::StoreSystemRegister {
            source,
            destination,
        } => {
            read_system(accesses, source);
            write_register(accesses, destination);
        }
        Instruction::BitString(operation) => add_bit_string_accesses(operation, accesses),
        Instruction::Nop
        | Instruction::NopWithDisplacement { .. }
        | Instruction::JumpRelative(_) => {}
        Instruction::JumpAndLink(_) => {
            write_register(
                accesses,
                Register::new(31).expect("R31 is the V810 link register"),
            );
        }
        Instruction::Branch { condition, .. } => read_condition(accesses, condition),
        Instruction::AddImmediate {
            source,
            destination,
            ..
        } => {
            read_register(accesses, source);
            write_register(accesses, destination);
            write_integer_flags(accesses);
        }
        Instruction::MoveAddress {
            source,
            destination,
            immediate,
        } => {
            read_register(accesses, source);
            write_register(accesses, destination);
            if source == Register::ZERO {
                references.push(StaticReference {
                    target: Reference::Address {
                        space: AddressSpace::Memory,
                        address: immediate as i32 as u32,
                    },
                    kind: ReferenceKind::Address,
                    occurrence: AccessOccurrence::Always,
                });
            }
        }
        Instruction::LogicalImmediate {
            operation,
            source,
            destination,
            ..
        } => {
            read_register(accesses, source);
            write_register(accesses, destination);
            if operation != crate::LogicalImmediateOperation::MoveHigh {
                write_logical_flags(accesses);
            }
        }
        Instruction::Memory {
            operation,
            displacement,
            base,
            register,
        } => add_memory_accesses(
            operation,
            displacement,
            base,
            register,
            accesses,
            references,
        ),
        Instruction::Floating {
            operation,
            source,
            destination,
        } => add_floating_accesses(operation, source, destination, accesses),
    }
}

fn add_register_operation(
    operation: RegisterOperation,
    source: Register,
    destination: Register,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_register(accesses, source);
    if !matches!(operation, RegisterOperation::Move | RegisterOperation::Not) {
        read_register(accesses, destination);
    }
    if operation != RegisterOperation::Compare {
        write_register(accesses, destination);
    }
    match operation {
        RegisterOperation::Move => {}
        RegisterOperation::Multiply
        | RegisterOperation::MultiplyUnsigned
        | RegisterOperation::Divide
        | RegisterOperation::DivideUnsigned => {
            write_register(accesses, Register::new(30).expect("R30 is valid"));
            write_logical_flags(accesses);
        }
        RegisterOperation::Or
        | RegisterOperation::And
        | RegisterOperation::Xor
        | RegisterOperation::Not => write_logical_flags(accesses),
        _ => write_integer_flags(accesses),
    }
}

fn add_memory_accesses(
    operation: MemoryOperation,
    displacement: i16,
    base: Register,
    register: Register,
    accesses: &mut Vec<LocationAccess<Location>>,
    references: &mut Vec<StaticReference<Reference>>,
) {
    use MemoryOperation::*;
    read_register(accesses, base);
    let (space, byte_len, kind) = match operation {
        LoadByte => (AddressSpace::Memory, 1, AccessKind::Read),
        LoadHalfword => (AddressSpace::Memory, 2, AccessKind::Read),
        LoadWord | CompareExchange => (AddressSpace::Memory, 4, AccessKind::Read),
        StoreByte => (AddressSpace::Memory, 1, AccessKind::Write),
        StoreHalfword => (AddressSpace::Memory, 2, AccessKind::Write),
        StoreWord => (AddressSpace::Memory, 4, AccessKind::Write),
        InputByte => (AddressSpace::Io, 1, AccessKind::Read),
        InputHalfword => (AddressSpace::Io, 2, AccessKind::Read),
        InputWord => (AddressSpace::Io, 4, AccessKind::Read),
        OutputByte => (AddressSpace::Io, 1, AccessKind::Write),
        OutputHalfword => (AddressSpace::Io, 2, AccessKind::Write),
        OutputWord => (AddressSpace::Io, 4, AccessKind::Write),
    };
    let memory = Location::Memory(MemoryLocation {
        space,
        base,
        displacement,
        byte_len,
    });
    access(accesses, memory, kind, AccessOccurrence::Always);
    match operation {
        LoadByte | LoadHalfword | LoadWord | InputByte | InputHalfword | InputWord => {
            write_register(accesses, register)
        }
        StoreByte | StoreHalfword | StoreWord | OutputByte | OutputHalfword | OutputWord => {
            read_register(accesses, register)
        }
        CompareExchange => {
            read_register(accesses, register);
            access(
                accesses,
                Location::Register(Register::new(30).expect("R30 is valid")),
                AccessKind::Read,
                AccessOccurrence::Conditional,
            );
            write_register(accesses, register);
            access(
                accesses,
                memory,
                AccessKind::Write,
                AccessOccurrence::Always,
            );
            write_integer_flags(accesses);
        }
    }
    if base == Register::ZERO {
        let target = Reference::Memory {
            space,
            address: aligned_address(displacement, byte_len),
            byte_len,
        };
        references.push(StaticReference {
            target,
            kind: match kind {
                AccessKind::Read => ReferenceKind::Read,
                AccessKind::Write => ReferenceKind::Write,
            },
            occurrence: AccessOccurrence::Always,
        });
        if operation == CompareExchange {
            references.push(StaticReference {
                target,
                kind: ReferenceKind::Write,
                occurrence: AccessOccurrence::Always,
            });
        }
    }
}

fn aligned_address(displacement: i16, byte_len: u8) -> u32 {
    (displacement as i32 as u32) & !u32::from(byte_len - 1)
}

fn add_bit_string_accesses(
    operation: BitStringOperation,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    use AccessOccurrence::{Always, Conditional};
    use BitStringOperation::*;
    let search = matches!(
        operation,
        SearchZeroUp | SearchZeroDown | SearchOneUp | SearchOneDown
    );
    // A zero-length search still sets Z but leaves r27..r30 alone.
    // Arithmetic operations also have a zero-length case (Table 5-14).
    // Their address and offset registers are normalized on entry (§2.1.1).
    for index in (if search { 27 } else { 26 })..=30 {
        let reg = Location::Register(Register::new(index).expect("implicit bit-string register"));
        let read = if search && index != 28 {
            Conditional
        } else {
            Always
        };
        let write = if search || index == 28 {
            Conditional
        } else {
            Always
        };
        access(accesses, reg, AccessKind::Read, read);
        access(accesses, reg, AccessKind::Write, write);
    }
    access(
        accesses,
        Location::BitStringMemory(BitStringMemory::Source),
        AccessKind::Read,
        Conditional,
    );
    if search {
        write_psw(accesses, PswField::Zero);
    } else {
        let dst = Location::BitStringMemory(BitStringMemory::Destination);
        access(accesses, dst, AccessKind::Read, Conditional);
        access(accesses, dst, AccessKind::Write, Conditional);
    }
}

fn add_floating_accesses(
    operation: FloatingOperation,
    source: Register,
    destination: Register,
    accesses: &mut Vec<LocationAccess<Location>>,
) {
    read_register(accesses, source);
    if matches!(
        operation,
        FloatingOperation::Compare
            | FloatingOperation::Add
            | FloatingOperation::Subtract
            | FloatingOperation::Multiply
            | FloatingOperation::Divide
    ) {
        read_register(accesses, destination);
    }
    if operation != FloatingOperation::Compare {
        write_register(accesses, destination);
    }
    let integer_fields: &[PswField] = match operation {
        FloatingOperation::ConvertFloatToWord | FloatingOperation::TruncateFloatToWord => {
            &[PswField::Overflow, PswField::Sign, PswField::Zero]
        }
        _ => &[
            PswField::Carry,
            PswField::Overflow,
            PswField::Sign,
            PswField::Zero,
        ],
    };
    for field in integer_fields {
        write_psw(accesses, *field);
    }
    let conditional_fields: &[PswField] = match operation {
        FloatingOperation::Compare => &[PswField::FloatingReservedOperand],
        FloatingOperation::ConvertWordToFloat => &[PswField::FloatingPrecision],
        FloatingOperation::ConvertFloatToWord | FloatingOperation::TruncateFloatToWord => &[
            PswField::FloatingReservedOperand,
            PswField::FloatingInvalidOperation,
            PswField::FloatingPrecision,
        ],
        FloatingOperation::Add | FloatingOperation::Subtract | FloatingOperation::Multiply => &[
            PswField::FloatingReservedOperand,
            PswField::FloatingOverflow,
            PswField::FloatingUnderflow,
            PswField::FloatingPrecision,
        ],
        FloatingOperation::Divide => &[
            PswField::FloatingReservedOperand,
            PswField::FloatingInvalidOperation,
            PswField::FloatingDivideByZero,
            PswField::FloatingOverflow,
            PswField::FloatingUnderflow,
            PswField::FloatingPrecision,
        ],
    };
    for field in conditional_fields {
        access(
            accesses,
            Location::Psw(*field),
            AccessKind::Write,
            AccessOccurrence::Conditional,
        );
    }
}

// NEC Table 6-1. An ordinary TRAP saves the next PC. A divide
// exception and any duplexed exception save the current PC. Without
// PSW evidence expose the ordinary handler for incoming-edge checks.
fn exception_flow(
    kind: Boundary,
    handler: CodeLocation,
    at: CodeLocation,
    resume: CodeLocation,
    state: Option<ExceptionState>,
) -> ControlFlow {
    let boundary = match state {
        Some(ExceptionState { np: true, .. }) => ControlBoundary::Stop { kind },
        Some(ExceptionState { ep: true, .. }) => ControlBoundary::Trap {
            kind,
            target: Some(ControlTarget::Direct(0xffff_ffd0)),
            resume: Some(at),
        },
        _ => ControlBoundary::Trap {
            kind,
            target: Some(ControlTarget::Direct(handler)),
            resume: Some(resume),
        },
    };
    ControlFlow {
        action: ControlAction::Boundary(boundary),
        fallthrough: None,
        delay_slot: None,
    }
}

// DIVF.S, p. 60. A reserved, zero or normal dividend selects a
// different exception flag, but all three use the same vector.
fn floating_division_fault(accesses: &mut Vec<LocationAccess<Location>>, dividend: Register) {
    use PswField::{FloatingDivideByZero, FloatingInvalidOperation, FloatingReservedOperand};
    if dividend == Register::ZERO {
        write_psw(accesses, FloatingInvalidOperation);
    } else {
        for flag in [
            FloatingReservedOperand,
            FloatingInvalidOperation,
            FloatingDivideByZero,
        ] {
            access(
                accesses,
                Location::Psw(flag),
                AccessKind::Write,
                AccessOccurrence::Conditional,
            );
        }
    }
}

fn exception_frame(
    accesses: &mut Vec<LocationAccess<Location>>,
    kind: AccessKind,
    use_fe: Option<bool>,
) {
    use SystemRegister::{Eipc, Eipsw, Fepc, Fepsw};
    for (fe, regs) in [(false, [Eipc, Eipsw]), (true, [Fepc, Fepsw])] {
        if use_fe.is_some_and(|selected| selected != fe) {
            continue;
        }
        for reg in regs {
            access(
                accesses,
                Location::SystemRegister(reg),
                kind,
                if use_fe.is_some() {
                    AccessOccurrence::Always
                } else {
                    AccessOccurrence::Conditional
                },
            );
        }
    }
}

fn add_trap_accesses(accesses: &mut Vec<LocationAccess<Location>>, state: Option<ExceptionState>) {
    use AccessOccurrence::{Always, Conditional};
    use PswField::{
        AddressTrapEnable, DuplexedExceptionPending as Np, ExceptionPending as Ep, InterruptDisable,
    };
    // §6.1. Every path uses the PSW, either for the save frame or for
    // machine-fault acknowledge. The latter is a separate bus cycle, not RAM.
    read_psw(accesses, Np);
    read_system(accesses, SystemRegister::Psw);
    if state.is_some_and(|s| s.np) {
        return;
    }
    let nonfatal = if state.is_some() { Always } else { Conditional };
    access(accesses, Location::Psw(Ep), AccessKind::Read, nonfatal);
    exception_frame(accesses, AccessKind::Write, state.map(|s| s.ep));
    // U10082E §§2.2.3, 6.1: only EICC or FECC is replaced. ECR is
    // one location, so its other half is an input to the saved result.
    access(
        accesses,
        Location::SystemRegister(SystemRegister::Ecr),
        AccessKind::Read,
        nonfatal,
    );
    for loc in [
        Location::SystemRegister(SystemRegister::Ecr),
        Location::Psw(InterruptDisable),
        Location::Psw(AddressTrapEnable),
    ] {
        access(accesses, loc, AccessKind::Write, nonfatal);
    }
    if let Some(s) = state {
        write_psw(accesses, if s.ep { Np } else { Ep });
    } else {
        for field in [Ep, Np] {
            access(
                accesses,
                Location::Psw(field),
                AccessKind::Write,
                Conditional,
            );
        }
    }
}

fn read_condition(accesses: &mut Vec<LocationAccess<Location>>, condition: Condition) {
    use Condition::*;
    let fields: &[PswField] = match condition {
        Always | Never => &[],
        Overflow | NoOverflow => &[PswField::Overflow],
        CarryOrLower | NoCarryOrNotLower => &[PswField::Carry],
        ZeroOrEqual | NotZeroOrNotEqual => &[PswField::Zero],
        NotHigher | Higher => &[PswField::Carry, PswField::Zero],
        Negative | Positive => &[PswField::Sign],
        LessThan | GreaterOrEqual => &[PswField::Sign, PswField::Overflow],
        LessOrEqual | GreaterThan => &[PswField::Zero, PswField::Sign, PswField::Overflow],
    };
    for field in fields {
        read_psw(accesses, *field);
    }
}

fn write_integer_flags(accesses: &mut Vec<LocationAccess<Location>>) {
    for field in [
        PswField::Zero,
        PswField::Sign,
        PswField::Overflow,
        PswField::Carry,
    ] {
        write_psw(accesses, field);
    }
}

fn write_logical_flags(accesses: &mut Vec<LocationAccess<Location>>) {
    for field in [PswField::Zero, PswField::Sign, PswField::Overflow] {
        write_psw(accesses, field);
    }
}

fn read_register(accesses: &mut Vec<LocationAccess<Location>>, register: Register) {
    access(
        accesses,
        Location::Register(register),
        AccessKind::Read,
        AccessOccurrence::Always,
    );
}

fn write_register(accesses: &mut Vec<LocationAccess<Location>>, register: Register) {
    if register != Register::ZERO {
        access(
            accesses,
            Location::Register(register),
            AccessKind::Write,
            AccessOccurrence::Always,
        );
    }
}

fn read_system(accesses: &mut Vec<LocationAccess<Location>>, register: SystemRegister) {
    access(
        accesses,
        Location::SystemRegister(register),
        AccessKind::Read,
        AccessOccurrence::Always,
    );
}

fn write_system(accesses: &mut Vec<LocationAccess<Location>>, register: SystemRegister) {
    access(
        accesses,
        Location::SystemRegister(register),
        AccessKind::Write,
        AccessOccurrence::Always,
    );
}

fn read_psw(accesses: &mut Vec<LocationAccess<Location>>, field: PswField) {
    access(
        accesses,
        Location::Psw(field),
        AccessKind::Read,
        AccessOccurrence::Always,
    );
}

fn write_psw(accesses: &mut Vec<LocationAccess<Location>>, field: PswField) {
    access(
        accesses,
        Location::Psw(field),
        AccessKind::Write,
        AccessOccurrence::Always,
    );
}

fn access(
    accesses: &mut Vec<LocationAccess<Location>>,
    location: Location,
    kind: AccessKind,
    occurrence: AccessOccurrence,
) {
    accesses.push(LocationAccess {
        location,
        kind,
        occurrence,
    });
}

pub(crate) fn storage_relation(left: &Location, right: &Location) -> StorageRelation {
    if left == right {
        return StorageRelation::Same;
    }
    match (left, right) {
        (Location::SystemRegister(SystemRegister::Psw), Location::Psw(_))
        | (Location::Psw(_), Location::SystemRegister(SystemRegister::Psw)) => {
            StorageRelation::Overlapping
        }
        (Location::Memory(left), Location::Memory(right)) => memory_relation(*left, *right),
        (Location::CacheImage(source), Location::Memory(m))
        | (Location::Memory(m), Location::CacheImage(source)) => image_relation(*source, *m),
        (Location::Memory(m), Location::BitStringMemory(_))
        | (Location::BitStringMemory(_), Location::Memory(m))
            if m.space == AddressSpace::Io =>
        {
            StorageRelation::Disjoint
        }
        (
            Location::Memory(_) | Location::BitStringMemory(_) | Location::CacheImage(_),
            Location::Memory(_) | Location::BitStringMemory(_) | Location::CacheImage(_),
        ) => StorageRelation::Unknown,
        _ => StorageRelation::Disjoint,
    }
}

fn memory_relation(left: MemoryLocation, right: MemoryLocation) -> StorageRelation {
    if left.space != right.space {
        return StorageRelation::Disjoint;
    }
    if left.base != right.base
        || !matches!(left.byte_len, 1 | 2 | 4)
        || !matches!(right.byte_len, 1 | 2 | 4)
    {
        return StorageRelation::Unknown;
    }
    let block = |m: MemoryLocation| RelativeBytes {
        displacement: m.displacement,
        width: m.byte_len,
        selection: ByteSelection::Aligned,
    };
    block(left).relation(block(right), (left.base == Register::ZERO).then_some(0))
}

fn image_relation(source: Register, m: MemoryLocation) -> StorageRelation {
    if m.space == AddressSpace::Io {
        return StorageRelation::Disjoint;
    }
    if source != m.base || !matches!(m.byte_len, 1 | 2 | 4) {
        return StorageRelation::Unknown;
    }
    // Both image boundaries are multiples of every transfer width.
    // An aligned block intersects the image iff the unmasked address
    // belongs to it. Bound the offset from SA over all low bytes.
    let lo = i32::from(m.displacement);
    let hi = lo + if source == Register::ZERO { 0 } else { 255 };
    const SIZE: i32 = 128 * (8 + 4);
    if hi < 0 || lo >= SIZE {
        StorageRelation::Disjoint
    } else if lo >= 0 && hi < SIZE {
        StorageRelation::Overlapping
    } else {
        StorageRelation::Unknown
    }
}
