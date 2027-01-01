//! 80386 PRM §§3.8, 8.3 and 9.6.1. Code and stack widths do not
//! identify the privilege level, the gate type or the protected-mode bit.
use super::{
    AccessOccurrence::{self, Always, Conditional},
    Flag, ImplicitState, Instruction, Location, LocationAccess, OperandSize, Operation,
    SegmentRegister, read, read_flag, read_write_occurrence, write, write_flag,
};

type Accesses = Vec<LocationAccess<Location>>;

const ORDINARY: [Flag; 9] = [
    Flag::Carry,
    Flag::Parity,
    Flag::AuxiliaryCarry,
    Flag::Zero,
    Flag::Sign,
    Flag::Trap,
    Flag::Direction,
    Flag::Overflow,
    Flag::NestedTask,
];

// PUSHFD, like PUSHF, does not transfer RF or VM (PRM p. 80).
pub(super) fn save_low(accesses: &mut Accesses, occurrence: AccessOccurrence) {
    for flag in ORDINARY {
        read_flag(accesses, flag, occurrence);
    }
    read_flag(accesses, Flag::InterruptEnable, occurrence);
    read(accesses, Location::IoPrivilegeLevel, occurrence);
}

// POPF and ordinary, non-task IRET. Only a dword return can restore the
// high fields. IOPL is inspected for the protected-mode IF check, and
// is itself writable only by CPL 0. The old NT and VM select the return path.
pub(super) fn restore(accesses: &mut Accesses, iret: Option<OperandSize>) {
    if iret.is_some() {
        read_flag(accesses, Flag::NestedTask, Conditional);
        read_flag(accesses, Flag::Virtual8086, Conditional);
    }
    read(accesses, Location::IoPrivilegeLevel, Conditional);
    for flag in ORDINARY {
        write_flag(accesses, flag, Always);
    }
    write_flag(accesses, Flag::InterruptEnable, Conditional);
    write(accesses, Location::IoPrivilegeLevel, Conditional);
    if iret == Some(OperandSize::Doubleword) {
        write_flag(accesses, Flag::Resume, Always);
        write_flag(accesses, Flag::Virtual8086, Conditional);
    }
}

pub(super) fn exception_entry(
    instruction: &Instruction,
    occurrence: AccessOccurrence,
    accesses: &mut Accesses,
) {
    save_low(accesses, occurrence);
    // A 32-bit interrupt/trap gate saves the high fields. For faults,
    // the saved RF bit is forced to one (§12.3.1.1).
    read_flag(accesses, Flag::Virtual8086, Conditional);
    if matches!(
        instruction.operation(),
        Operation::Interrupt | Operation::InterruptOnOverflow
    ) {
        read_flag(accesses, Flag::Resume, Conditional);
    }
    read_write_occurrence(
        accesses,
        Location::SegmentRegister(SegmentRegister::Cs),
        occurrence,
    );
    write_flag(accesses, Flag::Trap, occurrence);
    // A trap gate preserves IF. Real-address entry does not clear NT.
    write_flag(accesses, Flag::InterruptEnable, Conditional);
    write_flag(accesses, Flag::NestedTask, Conditional);
    read(
        accesses,
        Location::Implicit(ImplicitState::InterruptDescriptorTable),
        occurrence,
    );
}
