//! CPU900H-42, -44 and -169..171. Operation columns shared by
//! the short identity examples and the address and operand products.
use tlcs900h::{
    ArithmeticOperation as A, BitOperation as B, Condition::*, CurrentRegister, ShiftOperation as S,
};

pub(super) const ALU: [A; 8] = [
    A::Add,
    A::AddCarry,
    A::Subtract,
    A::SubtractCarry,
    A::And,
    A::Xor,
    A::Or,
    A::Compare,
];
pub(super) const SHIFT: [S; 8] = [
    S::RotateLeftCircular,
    S::RotateRightCircular,
    S::RotateLeftCarry,
    S::RotateRightCarry,
    S::ShiftLeftArithmetic,
    S::ShiftRightArithmetic,
    S::ShiftLeftLogical,
    S::ShiftRightLogical,
];

pub(super) const CC: [tlcs900h::Condition; 16] = [
    False,
    LessThan,
    LessOrEqual,
    UnsignedLessOrEqual,
    ParityEvenOrOverflow,
    Minus,
    Zero,
    Carry,
    True,
    GreaterOrEqual,
    GreaterThan,
    UnsignedGreaterThan,
    ParityOddOrNoOverflow,
    Plus,
    NotZero,
    NotCarry,
];

pub(super) fn reg(i: u8) -> CurrentRegister {
    CurrentRegister::new(i).unwrap()
}

pub(super) const BITS: [B; 10] = [
    B::AndCarry,
    B::OrCarry,
    B::XorCarry,
    B::LoadCarry,
    B::StoreCarry,
    B::TestAndSet,
    B::Reset,
    B::Set,
    B::Change,
    B::Test,
];
