//! V30MZ-specific effects from NEC A13761EJ1V0UM00, pp. 15–16, 27–29 and 40,
//! with the WonderSwan flag and CVTBD cases from WSCpuTest 0.7.6.

#[cfg(kani)]
mod effects;

#[cfg(kani)]
mod proofs;

use crate::{
    AnalysisPoint, Flag, InstructionSemantics, InterruptState, Location, Operand, SegmentRegister,
    SemanticError, ShiftCount, VSeriesInstruction,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{self, Always, Conditional},
    LocationAccess, ReferenceKind, StaticSemantics,
};

pub(super) fn analyze(
    instruction: &VSeriesInstruction,
    at: &AnalysisPoint,
) -> Result<InstructionSemantics, SemanticError> {
    if matches!(instruction, VSeriesInstruction::BusLock(inner) if matches!(inner.as_ref(),VSeriesInstruction::Wait))
    {
        return poll(at, 1);
    }
    apply(instruction, at, v30::V30::semantics(instruction, at)?)
}

// A13761EJ1V0UM00 pp. 14–16, 20. BUSLOCKB stays high for a
// non-transfer. The wait resumes after the actual prefix run and POLL.
// Prefixes consume no interrupt-recognition steps of their own.
pub(super) fn poll(
    at: &AnalysisPoint,
    prefixes: usize,
) -> Result<InstructionSemantics, SemanticError> {
    let mut opcode = *at;
    opcode.location.off = opcode.location.off.wrapping_add(prefixes as u16);
    v30::V30::semantics(&VSeriesInstruction::Wait, &opcode)
}

pub(super) fn apply(
    instruction: &VSeriesInstruction,
    at: &AnalysisPoint,
    mut facts: InstructionSemantics,
) -> Result<InstructionSemantics, SemanticError> {
    use VSeriesInstruction::*;
    // A masked level changes only the transfers, never the source PC.
    if let Some(effective) = effective_prepare(instruction) {
        facts.location_accesses = v30::V30::semantics(&effective, at)?.location_accesses;
    }
    let op = match instruction {
        BusLock(inner) => inner.as_ref(),
        other => other,
    };
    match op {
        // A13761EJ1V0UM00 §5.3(1). Only MOV into SS and POP SS
        // retain the V30 segment-transfer inhibition.
        Mov {
            dest: Operand::Sreg(SegmentRegister::SS),
            ..
        }
        | Pop {
            dest: Operand::Sreg(SegmentRegister::SS),
        } => {}
        Mov {
            dest: Operand::Sreg(_),
            ..
        }
        | Mov {
            src: Operand::Sreg(_),
            ..
        }
        | Pop {
            dest: Operand::Sreg(_),
        } => {
            let next = facts
                .control_flow
                .fallthrough
                .as_mut()
                .expect("MOV or POP continues");
            next.interrupt_state = at.interrupt_state.after_ordinary_instruction();
        }
        // §5.3(5) and its final qualification. If IE was already set
        // the MZ can acknowledge INT immediately after EI.
        Sti => {
            let next = facts
                .control_flow
                .fallthrough
                .as_mut()
                .expect("EI continues");
            next.interrupt_state = match at.interrupt_state.enable_flag() {
                Some(false) => InterruptState::EnableAfterNextInstruction,
                None => InterruptState::EnableTimingUnknown,
                Some(true) => InterruptState::Enabled,
            };
        }
        // If the restored IE is zero INT remains disabled. If it rises
        // from zero to one the same one-instruction delay applies as for EI.
        Popf if at.interrupt_state.enable_flag() == Some(false) => {
            let next = facts
                .control_flow
                .fallthrough
                .as_mut()
                .expect("POP PSW continues");
            next.interrupt_state = InterruptState::InhibitedAfterFlagsRestore;
        }
        // The MZ uses the second byte as a radix (NEC hardware
        // manual, p. 15). WSCpuTest corroborates vector zero for
        // CVTBD with a zero divisor. Preserve the actual next IP.
        Aam { base: 0 } => {
            let resume = facts.control_flow.fallthrough.expect("V30 CVTBD continues");
            let entry = v30::divide_error_entry(resume);
            // Leave AX unchanged. The arithmetic flags still lose
            // their previous values (WSCpuTest testAamSingle).
            facts.location_accesses.retain(|a| {
                a.location != Location::Register16(crate::Register16::AX) || a.kind != Write
            });
            facts.location_accesses.extend(entry.location_accesses);
            facts.control_flow = entry.control_flow;
            facts.static_references = entry.static_references;
        }
        // FPO1 retains its full encoding and fallthrough but acts as NOP,
        // even when its ModR/M byte describes a memory operand.
        Esc { .. } => {
            facts.location_accesses.clear();
            facts.static_references.clear();
        }
        Popa => {
            // POP R reads all eight words on MZ, including the unused
            // saved SP between the two ranges read by the V30 (p. 15).
            facts
                .location_accesses
                .retain(|a| !matches!(a.location, Location::Memory(_)));
            facts.location_accesses.push(LocationAccess {
                location: Location::Memory(crate::MemoryLocation {
                    segment: crate::SegmentSelection::Register(crate::SegmentRegister::SS),
                    offset: crate::OffsetAddress::Stack,
                    byte_len: 16,
                }),
                kind: Read,
                occurrence: Always,
            });
        }
        Shl { count, .. }
        | Shr { count, .. }
        | Sar { count, .. }
        | Rol { count, .. }
        | Ror { count, .. }
        | Rcl { count, .. }
        | Rcr { count, .. } => shift_effects(&mut facts, op, *count),
        _ => {}
    }
    // A13761EJ1V0UM00 §3.1.5(j): the native/emulation mode and its
    // write-enable latch are not available. §5 specifies MD=1 on entry.
    let entry = match op {
        Int { .. } | Aam { base: 0 } => Some(Always),
        Into | Bound { .. } | Div { .. } | Idiv { .. } => Some(Conditional),
        _ => None,
    };
    if entry.is_some() || matches!(op, Pushf | Popf | Iret) {
        facts.location_accesses.retain(|a| {
            !matches!(
                a.location,
                Location::ModeWriteEnable | Location::Flag(Flag::Mode)
            )
        });
        if let Some(occurrence) = entry {
            facts.location_accesses.push(LocationAccess {
                location: Location::Flag(Flag::Mode),
                kind: Write,
                occurrence,
            });
        }
    }
    // BUSLOCK is effective only on memory and I/O transfers (p. 16).
    if matches!(instruction, BusLock(_))
        && !facts
            .location_accesses
            .iter()
            .any(|a| matches!(a.location, Location::Memory(_) | Location::Port { .. }))
    {
        facts
            .location_accesses
            .retain(|a| a.location != Location::BusLock);
    }
    Ok(facts)
}

// NEC p. 15 and WSCpuTest, ROL through SHRA. A masked count of
// zero can still consume carry through the left overflow calculation.
struct Shift {
    carry_input: Option<AccessOccurrence>,
    moving: Option<AccessOccurrence>,
}

impl Shift {
    fn new(op: &VSeriesInstruction, count: ShiftCount) -> Self {
        use VSeriesInstruction::*;
        let (moving, stopped) = match count {
            ShiftCount::Imm8(n) if n & 31 == 0 => (None, Some(Always)),
            ShiftCount::Cl => (Some(Conditional), Some(Conditional)),
            ShiftCount::Imm8(_) | ShiftCount::One => (Some(Always), None),
        };
        // Left V compares the result sign with outgoing CY. At rest that
        // is the incoming CY. Right V uses the two high result bits alone.
        let carry_input = match op {
            Rcl { .. } => Some(Always),
            Rcr { .. } => moving,
            Shl { .. } | Rol { .. } => stopped,
            _ => None,
        };
        Self {
            carry_input,
            moving,
        }
    }

    // Only carry and a register destination require a moving bit.
    // In particular a memory operand is written even at count zero.
    fn write(&self, location: &Location) -> Option<AccessOccurrence> {
        match location {
            Location::Flag(Flag::Carry) | Location::Register8(_) | Location::Register16(_) => {
                self.moving
            }
            _ => Some(Always),
        }
    }
}

fn shift_effects(facts: &mut InstructionSemantics, op: &VSeriesInstruction, count: ShiftCount) {
    let shift = Shift::new(op, count);
    if count == ShiftCount::Imm8(0) {
        // Only the raw zero stops before writeback on the native V30.
        // The MZ still stores the fetched operand and recomputes flags.
        stopped_writes(facts, op);
    } else {
        facts.location_accesses.retain_mut(|a| match a.kind {
            Read => a.location != Location::Flag(Flag::Carry),
            Write => {
                let Some(when) = shift.write(&a.location) else {
                    return false;
                };
                a.occurrence = when;
                true
            }
        });
        for r in &mut facts.static_references {
            if r.kind == ReferenceKind::Write {
                r.occurrence = Always;
            }
        }
    }
    if let Some(occurrence) = shift.carry_input {
        facts.location_accesses.push(LocationAccess {
            location: Location::Flag(Flag::Carry),
            kind: Read,
            occurrence,
        });
    }
}

fn stopped_writes(facts: &mut InstructionSemantics, op: &VSeriesInstruction) {
    use VSeriesInstruction::{Sar, Shl, Shr};
    if let Some(mut m) = facts
        .location_accesses
        .iter()
        .find(|a| a.kind == Read && matches!(a.location, Location::Memory(_)))
        .cloned()
    {
        m.kind = Write;
        facts.location_accesses.push(m);
    }
    if let Some(mut r) = facts
        .static_references
        .iter()
        .find(|r| r.kind == ReferenceKind::Read)
        .cloned()
    {
        r.kind = ReferenceKind::Write;
        facts.static_references.push(r);
    }
    let bits: &[Flag] = if matches!(op, Shl { .. } | Shr { .. } | Sar { .. }) {
        &[
            Flag::Parity,
            Flag::AuxiliaryCarry,
            Flag::Zero,
            Flag::Sign,
            Flag::Overflow,
        ]
    } else {
        &[Flag::Overflow]
    };
    for &flag in bits {
        facts.location_accesses.push(LocationAccess {
            location: Location::Flag(flag),
            kind: Write,
            occurrence: Always,
        });
    }
}

// A13761EJ1V0UM00 p. 15. PREPARE uses only the low five level bits on
// the MZ. Keep the original byte in the instruction and its encoding.
fn normalized_level(level: u8) -> Option<u8> {
    (level > 31).then_some(level & 31)
}

fn effective_prepare(instruction: &VSeriesInstruction) -> Option<VSeriesInstruction> {
    use VSeriesInstruction::{BusLock, Enter};
    match instruction {
        Enter {
            frame_size,
            nesting_level,
        } => normalized_level(*nesting_level).map(|level| Enter {
            frame_size: *frame_size,
            nesting_level: level,
        }),
        BusLock(inner) => effective_prepare(inner).map(|enter| BusLock(Box::new(enter))),
        _ => None,
    }
}
