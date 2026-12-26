//! DDI 0100I A2.5 and A4.1.39. MSR has one encoding and different
//! allocated flag bits on the two architectures.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Implemented PSR bits for the shared MSR instruction.
pub enum StatusLayout {
    /// ARM7TDMI implements the NZCV condition flags.
    Armv4T,
    /// ARM946E-S also implements the sticky DSP saturation flag.
    Armv5Te,
}

impl StatusLayout {
    /// Derives the ARM-state MSR effects under the selected PSR layout.
    /// Register operands leave the new mode unresolved on a privileged
    /// control write. An immediate supplies the mode directly.
    pub fn msr_semantics(
        self,
        at: AnalysisPoint,
        condition: Condition,
        destination: StatusRegister,
        mask: StatusMask,
        source: StatusSource,
    ) -> Result<InstructionSemantics, SemanticError> {
        let instruction = ArmInstruction::MoveToStatusRegister {
            condition,
            destination,
            mask,
            source,
        };
        validate_arm_context(&instruction, at)?;
        let mut accesses = Vec::new();
        let occurrence = predicate_occurrence(condition);
        read_condition(&mut accesses, condition);
        let current = destination == StatusRegister::Current;
        let can_control = !current || at.mode != ProcessorMode::User;
        let controls = can_control && mask.bits() & StatusMask::CONTROL.bits() != 0;
        let mode = match source {
            StatusSource::Register(r) => {
                read_register(&mut accesses, at, r, occurrence);
                ProcessorMode::Unknown
            }
            StatusSource::Immediate(imm) => {
                let bits = imm.resolved_value();
                let unallocated = match self {
                    Self::Armv4T => 0x0fff_ff00,
                    Self::Armv5Te => 0x07ff_ff00,
                };
                if bits & unallocated != 0 || (current && can_control && bits & 0x20 != 0) {
                    return Err(SemanticError::InvalidStatusImmediate { value: bits });
                }
                if controls {
                    mode_from_bits(bits)
                        .ok_or(SemanticError::InvalidStatusImmediate { value: bits })?
                } else {
                    at.mode
                }
            }
        };
        let mut next = AnalysisPoint::arm(at.location.wrapping_add(4), at.mode);
        if controls {
            if current {
                let guard = if at.mode == ProcessorMode::Unknown {
                    AccessOccurrence::Conditional
                } else {
                    occurrence
                };
                write(&mut accesses, Location::PrivilegedControl, guard);
                // An ignored write in User mode or a failed predicate
                // can leave the mode unchanged. MSR cannot switch to Thumb.
                next.mode = if at.mode == mode
                    || (at.mode != ProcessorMode::Unknown && condition == Condition::Always)
                {
                    mode
                } else {
                    ProcessorMode::Unknown
                };
            } else {
                write(
                    &mut accesses,
                    Location::StatusField {
                        status: saved_status(at.mode),
                        field: StatusField::Control,
                    },
                    occurrence,
                );
            }
        }
        if mask.bits() & StatusMask::FLAGS.bits() != 0 {
            if current {
                write_nzcv(&mut accesses, occurrence);
                if self == Self::Armv5Te {
                    write(&mut accesses, Location::Flag(Flag::Saturation), occurrence);
                }
            } else {
                write(
                    &mut accesses,
                    Location::StatusField {
                        status: saved_status(at.mode),
                        field: StatusField::Flags,
                    },
                    occurrence,
                );
            }
        }
        // Neither layout allocates the x or s byte.
        Ok(InstructionSemantics {
            control_flow: ControlFlow {
                action: ControlAction::Continue,
                fallthrough: Some(next),
                delay_slot: None,
            },
            location_accesses: accesses,
            static_references: Vec::new(),
        })
    }
}

fn mode_from_bits(value: u32) -> Option<ProcessorMode> {
    use ProcessorMode::*;
    Some(match value & 31 {
        0x10 => User,
        0x11 => Fiq,
        0x12 => Irq,
        0x13 => Supervisor,
        0x17 => Abort,
        0x1b => Undefined,
        0x1f => System,
        _ => return None,
    })
}

pub(super) fn requires_exception_mode(instruction: &ArmInstruction) -> bool {
    use ArmInstruction::*;
    match instruction {
        MoveStatusToRegister {
            source: StatusRegister::Saved,
            ..
        }
        | MoveToStatusRegister {
            destination: StatusRegister::Saved,
            ..
        }
        | BlockTransfer {
            user_registers: true,
            ..
        } => true,
        DataProcessing {
            destination: Register::PC,
            set_flags: true,
            operation,
            ..
        } => !operation.is_test(),
        _ => false,
    }
}

pub(super) fn relation(left: &Location, right: &Location) -> Option<StorageRelation> {
    use StorageRelation::*;
    let piece = |l: &Location| match *l {
        Location::Status(status) => Some((status, None)),
        Location::StatusField { status, field } => Some((status, Some(field))),
        _ => None,
    };
    let (a, x) = piece(left)?;
    let (b, y) = piece(right)?;
    if x.is_some() && y.is_some() && x != y {
        return Some(Disjoint);
    }
    Some(match (a, b) {
        _ if a == b && x == y => Same,
        _ if a == b => Overlapping,
        (StatusLocation::SavedUnknown, StatusLocation::Saved(_))
        | (StatusLocation::Saved(_), StatusLocation::SavedUnknown) => Unknown,
        _ => Disjoint,
    })
}
