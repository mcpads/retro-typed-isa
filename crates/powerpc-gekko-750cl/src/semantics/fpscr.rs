//! Explicit FPSCR transfers. PowerPC Programming Environments Manual,
//! table 2-4. Bit numbers follow IBM notation (FX is bit 0).

use super::*;
use crate::BitIndex;
use AccessOccurrence::{Always, Conditional};

fn bit(n: u8) -> Location {
    Location::FloatingStatusBit(BitIndex::from_field(n))
}

fn exception(n: u8) -> bool {
    matches!(n, 3..=12 | 21..=23)
}

fn writable(n: u8) -> bool {
    // FEX and VX are derived, and bit 20 is reserved.
    !matches!(n, 1 | 2 | 20)
}

fn summaries(accesses: &mut Vec<LocationAccess<Location>>, n: u8) {
    // VX is the OR of invalid-operation flags. FEX depends on all
    // exception classes (including VX) and their respective enables.
    if matches!(n, 7..=12 | 21..=23) {
        write(accesses, bit(2), Conditional);
    }
    if exception(n) || matches!(n, 24..=28) {
        write(accesses, bit(1), Conditional);
    }
}

fn write_field(accesses: &mut Vec<LocationAccess<Location>>, field: u8, clear_exceptions: bool) {
    let bits = 4 * field..4 * field + 4;
    let selected = |n| writable(n) && (!clear_exceptions || n == 0 || exception(n));
    let whole = bits.clone().all(selected);
    if whole {
        write(accesses, Location::FloatingStatusField(field), Always);
    }
    for n in bits.filter(|&n| selected(n)) {
        if !whole {
            write(accesses, bit(n), Always);
        }
        summaries(accesses, n);
    }
}

pub(super) fn accesses(instruction: &Instruction, accesses: &mut Vec<LocationAccess<Location>>) {
    use InstructionForm::*;
    match (instruction.form(), instruction.operands()) {
        (Mtfsf, [Operand::FpscrFieldMask(mask), src]) => {
            read_operand(accesses, *src);
            for field in 0..8 {
                if mask.bits() & (0x80 >> field) != 0 {
                    write_field(accesses, field, false);
                }
            }
        }
        (Mtfsfi, [Operand::ConditionRegisterField(field), _]) => {
            write_field(accesses, field.value(), false)
        }
        (Mtfsb0 | Mtfsb1, [Operand::ConditionRegisterBit(index)]) => {
            let n = index.value();
            if instruction.form() == Mtfsb1 && exception(n) {
                // Only a 0-to-1 transition sets FX implicitly. MTFSF
                // and MTFSFI instead supply FX directly via field 0.
                read(accesses, bit(n), Always);
                write(accesses, bit(0), Conditional);
            }
            if writable(n) {
                write(accesses, bit(n), Always);
                summaries(accesses, n);
            }
        }
        (Mcrfs, [dst, Operand::ConditionRegisterField(field)]) => {
            read(
                accesses,
                Location::FloatingStatusField(field.value()),
                Always,
            );
            write_operand(accesses, *dst);
            write_field(accesses, field.value(), true);
        }
        _ => unreachable!("validated FPSCR transfer"),
    }
}
