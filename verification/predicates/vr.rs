// NEC VR4300 p. 565. Predicate names in increasing condition field order.
use vr4300::FloatingComparePredicate::{self, *};

pub(crate) const PREDICATES: [FloatingComparePredicate; 16] = [
    False,
    Unordered,
    Equal,
    UnorderedOrEqual,
    OrderedLessThan,
    UnorderedOrLessThan,
    OrderedLessThanOrEqual,
    UnorderedOrLessThanOrEqual,
    SignalingFalse,
    NotGreaterOrLessOrEqual,
    SignalingEqual,
    NotGreaterOrLess,
    LessThan,
    NotGreaterOrEqual,
    LessThanOrEqual,
    NotGreaterThan,
];
