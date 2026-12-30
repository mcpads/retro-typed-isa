//! Exact, unconditional register writes. The profile's access facts have
//! already removed conditional, conflicting and possibly aliased writes.
use super::{
    A, AnalysisPoint, Byte, I, L, LAST_BYTE, Long, SP, Value, View, Word, address, valid_step,
};
use ::tlcs900h::{
    ArithmeticOperation as Alu, Condition, CurrentRegister, DestinationMemoryInstruction as D,
    DestinationMemoryOperation, MainInstruction as M, OperandSize as Size, RegisterEncoding,
    RegisterInstruction as R, RegisterOperation, SourceMemoryInstruction as S,
    SourceMemoryOperation,
};

fn arithmetic(op: Alu, lhs: u32, rhs: u32) -> Value {
    Some(match op {
        Alu::Add => lhs.wrapping_add(rhs),
        Alu::Subtract => lhs.wrapping_sub(rhs),
        Alu::And => lhs & rhs,
        Alu::Or => lhs | rhs,
        Alu::Xor => lhs ^ rhs,
        _ => return None,
    })
}

fn adjusted(view: View, delta: i32, read: &impl Fn(&L) -> Value) -> Value {
    Some(view.read(read)?.wrapping_add_signed(delta))
}

fn selected_sp(reg: RegisterEncoding, size: Size) -> bool {
    match reg {
        RegisterEncoding::Current(r) => size != Byte && r.index() == 7,
        RegisterEncoding::Extended(r) => r.code() >= 0xfc,
    }
}

// CPU900H-57–58, -119–129, -148. A and F each occupy one byte.
// RETD's encoded field is unsigned in the codec but denotes signed d16.
fn main(op: M, dest: View, read: &impl Fn(&L) -> Value) -> Value {
    if let M::LoadCurrentImmediate { value, .. } = op {
        return Some(value);
    }
    if dest != SP {
        return None;
    }
    let delta = match op {
        M::PushAccumulator | M::PushFlags | M::PushImmediateByte(_) => -1,
        M::PopAccumulator | M::PopFlags => 1,
        M::PushStatus | M::PushImmediateWord(_) => -2,
        M::PopStatus => 2,
        M::PushCurrent { size, .. } => -(size.byte_len() as i32),
        M::PopCurrent { destination, size } if destination.index() != 7 => size.byte_len() as i32,
        M::CallDirect16(_) | M::CallDirect24(_) | M::CallRelative(_) => -4,
        M::Return => 4,
        M::ReturnAndDeallocate(d) => 4 + i32::from(d as i16),
        M::ReturnFromInterrupt => 6,
        M::SoftwareInterrupt(_) => -6,
        _ => return None,
    };
    adjusted(SP, delta, read)
}

fn register(
    op: RegisterOperation,
    at: AnalysisPoint,
    dest: View,
    read: &impl Fn(&L) -> Value,
) -> Value {
    let bank = at.current_bank;
    let selected = |size| View::selected(bank, op.register, size);
    let current = |r| View::current(bank, r, op.size);
    let width = op.size.byte_len() as i32;
    match op.instruction {
        R::Push if dest == SP => adjusted(SP, -width, read),
        R::Pop if dest == SP && !selected_sp(op.register, op.size) => adjusted(SP, width, read),
        // LINK first saves the old frame register, then allocates locals.
        // UNLK first moves the frame address to XSP, then pops (pp. 100,151).
        R::Link(d) if !selected_sp(op.register, op.size) => {
            let saved = adjusted(SP, -4, read)?;
            Some(if dest == SP {
                saved.wrapping_add_signed(d.into())
            } else {
                saved
            })
        }
        R::Unlink if dest == SP && !selected_sp(op.register, op.size) => {
            adjusted(selected(Long)?, 4, read)
        }
        // CPU900H-110. The accumulated value is unknown, even if XHL
        // itself was selected as the accumulator.
        R::MultiplyAccumulate => {
            let hl = View::current(bank, CurrentRegister::new(3).ok()?, Long)?;
            if dest == hl && selected(Long)? != hl {
                adjusted(hl, -2, read)
            } else {
                None
            }
        }
        R::LoadImmediate(n) => Some(n),
        R::LoadSmallImmediate(n) => Some(n.into()),
        R::LoadFromCurrent(r) => current(r)?.read(read),
        R::LoadToCurrent(_) => selected(op.size)?.read(read),
        R::ExchangeCurrent(r) => {
            let other = if dest == current(r)? {
                selected(op.size)?
            } else {
                current(r)?
            };
            other.read(read)
        }
        R::Increment(n) => adjusted(dest, n.into(), read),
        R::Decrement(n) => adjusted(dest, -i32::from(n), read),
        R::DecrementJump(_) => adjusted(dest, -1, read),
        R::Complement => Some(!dest.read(read)?),
        R::Negate => Some(dest.read(read)?.wrapping_neg()),
        R::ArithmeticImmediate { operation, value } => {
            arithmetic(operation, dest.read(read)?, value)
        }
        R::ArithmeticCurrent { operation, .. } => {
            arithmetic(operation, dest.read(read)?, selected(op.size)?.read(read)?)
        }
        _ => None,
    }
}

// Parse the update separately so a second, implicit XSP write is
// recognized even if the encoded step and transfer width disagree.
fn update(a: A, at: AnalysisPoint) -> Option<(View, i32)> {
    let (r, delta) = match a {
        A::PreDecrement { register, step } => (register, -i32::from(step.bytes())),
        A::PostIncrement { register, step } => (register, i32::from(step.bytes())),
        _ => return None,
    };
    Some((View::extended(at.current_bank, r, Long)?, delta))
}

fn source(
    op: SourceMemoryOperation,
    at: AnalysisPoint,
    dest: View,
    read: &impl Fn(&L) -> Value,
) -> Value {
    let auto = update(op.source, at);
    if op.instruction == S::Push && dest == SP {
        if matches!(auto, Some((SP, _))) {
            return None;
        }
        return adjusted(SP, -(op.size.byte_len() as i32), read);
    }
    // CPU900H-159. Only the nonrepeated forms have a single step.
    match op.instruction {
        S::LoadIncrement | S::LoadDecrement | S::CompareIncrement | S::CompareDecrement => {
            let A::CurrentIndirect(src) = op.source else {
                return None;
            };
            let bc = View::current(at.current_bank, CurrentRegister::new(1).ok()?, Word);
            if src.index() == 1 {
                return None;
            }
            if Some(dest) == bc {
                return adjusted(dest, -1, read);
            }
            let step = op.size.byte_len() as i32;
            let delta = if matches!(op.instruction, S::LoadIncrement | S::CompareIncrement) {
                step
            } else {
                -step
            };
            return adjusted(dest, delta, read);
        }
        _ => {}
    }
    let (pointer, delta) = auto?;
    if dest != pointer || !valid_step(op.source, op.size.byte_len() as u8) {
        return None;
    }
    // Do not infer a pointer result when a load also writes that register.
    match op.instruction {
        S::LoadToCurrent(r)
        | S::ExchangeCurrent(r)
        | S::ArithmeticCurrent {
            current: r,
            destination_is_memory: false,
            ..
        } if pointer.may_share_current(at.current_bank, r, op.size) => return None,
        S::MultiplyCurrent { .. }
        | S::DivideCurrent { .. }
        | S::RotateLeftDigit
        | S::RotateRightDigit => return None,
        _ => {}
    }
    adjusted(pointer, delta, read)
}

fn destination(
    op: DestinationMemoryOperation,
    at: AnalysisPoint,
    dest: View,
    read: &impl Fn(&L) -> Value,
) -> Value {
    let auto = update(op.destination, at);
    if dest == SP {
        let delta = match op.instruction {
            D::PopByte => Some(1),
            D::PopWord => Some(2),
            D::Call(Condition::True) => Some(-4),
            D::Return(Condition::True) => Some(4),
            _ => None,
        };
        if let Some(delta) = delta {
            if matches!(auto, Some((SP, _))) {
                return None;
            }
            return adjusted(SP, delta, read);
        }
    }
    if auto.is_some() {
        let width = match op.instruction {
            D::LoadImmediateByte(_)
            | D::PopByte
            | D::LoadFromDirect16Byte(_)
            | D::CarryAccumulator(_)
            | D::BitImmediate { .. } => 1,
            D::LoadImmediateWord(_)
            | D::PopWord
            | D::LoadFromDirect16Word(_)
            | D::LoadAddressWord(_) => 2,
            D::LoadAddressLong(_) => 4,
            D::LoadFromCurrent { size, .. } => size.byte_len() as u8,
            D::Call(_) | D::Jump(_) | D::Return(_) => return None,
        };
        if !valid_step(op.destination, width) {
            return None;
        }
    }
    if let D::LoadAddressWord(r) | D::LoadAddressLong(r) = op.instruction {
        let size = if matches!(op.instruction, D::LoadAddressWord(_)) {
            Word
        } else {
            Long
        };
        let result = View::current(at.current_bank, r, size)?;
        if auto.is_some_and(|(p, _)| p.same_parent(result)) {
            return None;
        }
        if dest == result {
            let n = address(op.destination, at, read)?;
            // CPU900H-4 and -90. The profile's 24-bit static reference
            // cannot justify the high byte of a wrapping long result.
            if matches!(op.destination, A::PcRelative(_))
                && size == Long
                && (n > LAST_BYTE || at.location > LAST_BYTE - 4)
            {
                return None;
            }
            return Some(n);
        }
    }
    let (pointer, delta) = auto?;
    if pointer != dest {
        return None;
    }
    adjusted(pointer, delta, read)
}

pub(super) fn written(ins: I, at: AnalysisPoint, dest: View, read: &impl Fn(&L) -> Value) -> Value {
    match ins {
        I::Main(op) => main(op, dest, read),
        I::Register(op) => register(op, at, dest, read),
        I::SourceMemory(op) => source(op, at, dest, read),
        I::DestinationMemory(op) => destination(op, at, dest, read),
    }
}
