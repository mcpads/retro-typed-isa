//! ARM DDI 0100I A3.2, ordered by the condition field.
use arm7tdmi::Condition as C;

pub(crate) const CONDITIONS: [C; 15] = [
    C::Equal,
    C::NotEqual,
    C::CarrySet,
    C::CarryClear,
    C::Negative,
    C::PositiveOrZero,
    C::Overflow,
    C::NoOverflow,
    C::UnsignedHigher,
    C::UnsignedLowerOrSame,
    C::SignedGreaterOrEqual,
    C::SignedLessThan,
    C::SignedGreaterThan,
    C::SignedLessOrEqual,
    C::Always,
];
