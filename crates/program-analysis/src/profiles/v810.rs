//! NEC V810 U10082E §§2.1.1 and 5.3. Interpret the 32-bit GPR results
//! of ordinary integer instructions. System, memory, and floating-point
//! values require additional information and remain unknown.
use crate::{RegisterProfile, RegisterValue};
use ::v810::{
    Condition, ImmediateOperation as Imm, Instruction as I,
    Location::{self, Register as Reg},
    LogicalImmediateOperation as Logic, PswField, Register as R, RegisterOperation as Op,
    ShiftOperation, V810,
};
use RegisterValue::{Constant, Unknown, UnsignedRange};

type Value = RegisterValue<Location>;

// MUL and DIV place their secondary result in r30. If the destination
// itself is r30 the low word or quotient takes precedence (pp. 58–61,
// 73–76). A zero divisor does not supply a normal arithmetic result.
fn pair(op: Op, left: Value, right: Value, primary: bool) -> Value {
    let (Constant(x), Constant(y)) = (left, right) else {
        return Unknown;
    };
    let (result, second) = match op {
        Op::Multiply | Op::MultiplyUnsigned => {
            let bits = super::word_product(x, y, op == Op::Multiply);
            (bits as u32, (bits >> 32) as u32)
        }
        Op::Divide if y != 0 => {
            let (x, y) = (x as i32, y as i32);
            (x.wrapping_div(y) as u32, x.wrapping_rem(y) as u32)
        }
        Op::DivideUnsigned if y != 0 => (x / y, x % y),
        _ => return Unknown,
    };
    Constant(if primary { result } else { second })
}

fn register(op: Op, source: R, dest: R, output: R, read: impl Fn(R) -> Value) -> Value {
    let rhs = read(source);
    if matches!(
        op,
        Op::Multiply | Op::MultiplyUnsigned | Op::Divide | Op::DivideUnsigned
    ) && (output == dest || output.index() == 30)
    {
        return pair(op, read(dest), rhs, output == dest);
    }
    if dest != output {
        return Unknown;
    }
    let lhs = || read(dest);
    match op {
        Op::Move => rhs,
        Op::Not => rhs.constant().map(|x| !x).into(),
        Op::Add => lhs().plus(rhs),
        Op::Subtract | Op::Xor if source == dest => Constant(0),
        Op::Subtract => match rhs {
            Constant(n) => lhs().add_signed(n.wrapping_neg() as i32),
            _ => Unknown,
        },
        Op::And => lhs().and(rhs),
        Op::Or | Op::Xor if rhs == Constant(0) => lhs(),
        Op::Or | Op::Xor => lhs()
            .constant()
            .zip(rhs.constant())
            .map(|(x, y)| if op == Op::Or { x | y } else { x ^ y })
            .into(),
        Op::ShiftLeft | Op::ShiftRight | Op::ShiftRightArithmetic => {
            let Constant(count) = rhs else { return Unknown };
            let n = (count & 31) as u8;
            match op {
                Op::ShiftLeft => lhs().left(n),
                Op::ShiftRight => lhs().right(n),
                _ => lhs().arithmetic_right(n),
            }
        }
        _ => Unknown,
    }
}

impl RegisterProfile for V810 {
    inline_encoding!();

    // The two directions of bit-string search have the same storage facts.
    const RETAIN_INSTRUCTIONS: bool = true;

    fn tracks(location: &Location) -> bool {
        matches!(
            location,
            Reg(_)
                | Location::Psw(
                    PswField::Sign | PswField::Zero | PswField::Carry | PswField::Overflow
                )
        )
    }

    fn accepts_input(_: &u32, location: &Location, n: u32) -> bool {
        Self::entry_base(location)
            || (matches!(location, Location::Psw(_)) && Self::tracks(location) && n <= 1)
    }

    fn initial(location: &Location) -> Option<u32> {
        (*location == Reg(R::ZERO)).then_some(0)
    }

    fn entry_base(location: &Location) -> bool {
        matches!(location, Reg(r) if *r != R::ZERO)
    }

    fn constant(
        i: &I,
        pc: &u32,
        l: &Location,
        read: impl Fn(&Location) -> Option<u32>,
    ) -> Option<u32> {
        Self::value(i, pc, l, |l| read(l).into()).constant()
    }

    fn result_mask(
        i: &I,
        _: &u32,
        _: &Location,
        read: impl Fn(&Location) -> Option<u32>,
    ) -> Option<u32> {
        match *i {
            I::LogicalImmediate {
                operation: Logic::And,
                immediate,
                ..
            } => Some(immediate.into()),
            I::Register {
                operation: Op::And,
                source,
                destination,
            } => read(&Reg(source)).or_else(|| read(&Reg(destination))),
            _ => None,
        }
    }

    fn value(i: &I, pc: &u32, l: &Location, read: impl Fn(&Location) -> Value) -> Value {
        let Reg(out) = *l else { return Unknown };
        if out == R::ZERO {
            return Constant(0);
        }
        let reg = |r| {
            if r == R::ZERO {
                Constant(0)
            } else {
                read(&Reg(r))
            }
        };
        match *i {
            I::Register {
                operation,
                source,
                destination,
            } => register(operation, source, destination, out, reg),
            I::Immediate {
                operation,
                immediate,
                destination,
            } if destination == out => {
                let delta = i32::from(immediate);
                match operation {
                    Imm::Move => Constant(delta as u32),
                    Imm::Add => reg(out).add_signed(delta),
                    Imm::Compare => Unknown,
                }
            }
            I::AddImmediate {
                source,
                immediate,
                destination,
            }
            | I::MoveAddress {
                source,
                immediate,
                destination,
            } if destination == out => reg(source).add_signed(i32::from(immediate)),
            I::LogicalImmediate {
                operation,
                source,
                immediate,
                destination,
            } if destination == out => {
                let x = reg(source);
                let n = u32::from(immediate);
                match operation {
                    // MOVHI adds the shifted immediate to the entire source.
                    Logic::MoveHigh => x.add_signed((n << 16) as i32),
                    Logic::And => x.masked(n),
                    Logic::Or | Logic::Xor if n == 0 => x,
                    Logic::Or => x.constant().map(|x| x | n).into(),
                    Logic::Xor => x.constant().map(|x| x ^ n).into(),
                }
            }
            I::ShiftImmediate {
                operation,
                amount,
                destination,
            } if destination == out && amount < 32 => match operation {
                ShiftOperation::Left => reg(out).left(amount),
                ShiftOperation::Right => reg(out).right(amount),
                ShiftOperation::RightArithmetic => reg(out).arithmetic_right(amount),
            },
            I::SetFlag {
                condition,
                destination,
            }
            | I::SetFlagWithBit4 {
                condition,
                destination,
            } if destination == out => match condition {
                Condition::Always => Constant(1),
                Condition::Never => Constant(0),
                _ => UnsignedRange { min: 0, max: 1 },
            },
            I::JumpAndLink(_) if out == R::LINK => Constant(pc.wrapping_add(4)),
            _ => Unknown,
        }
    }
}
