//! Architectural storage comparisons for Gekko and PowerPC 750CL.
use super::*;
use typed_isa_core::{ByteSelection, RelativeBytes};

pub(crate) fn storage_relation(left: &Location, right: &Location) -> StorageRelation {
    use StorageRelation::*;
    if left == right {
        return Same;
    }
    if let (Some(a), Some(b)) = (time_base(left), time_base(right)) {
        return if a == b { Same } else { Disjoint };
    }
    if let (Some(a), Some(b)) = (register_bytes(left), register_bytes(right)) {
        return if a == b {
            Same
        } else if a & b == 0 {
            Disjoint
        } else {
            Overlapping
        };
    }
    match (left, right) {
        (Location::SpecialPurposeRegister(a), Location::SpecialPurposeRegister(b)) => {
            if supervisor_view(*a) == supervisor_view(*b) {
                Same
            } else {
                Disjoint
            }
        }
        (Location::ConditionRegister, Location::ConditionField(_) | Location::ConditionBit(_))
        | (Location::ConditionField(_) | Location::ConditionBit(_), Location::ConditionRegister) => {
            Overlapping
        }
        (Location::ConditionField(field), Location::ConditionBit(bit))
        | (Location::ConditionBit(bit), Location::ConditionField(field)) => {
            if bit.value() / 4 == field.value() {
                Overlapping
            } else {
                Disjoint
            }
        }
        (
            Location::GeneralRegisterRangeSelectedByXer { .. },
            Location::GeneralRegister(_)
            | Location::GeneralRegisterRange { .. }
            | Location::GeneralRegisterRangeSelectedByXer { .. },
        )
        | (
            Location::GeneralRegister(_) | Location::GeneralRegisterRange { .. },
            Location::GeneralRegisterRangeSelectedByXer { .. },
        ) => Unknown,
        (
            Location::FloatingStatusControl,
            Location::FloatingStatusField(_) | Location::FloatingStatusBit(_),
        )
        | (
            Location::FloatingStatusField(_) | Location::FloatingStatusBit(_),
            Location::FloatingStatusControl,
        ) => Overlapping,
        (Location::FloatingStatusField(field), Location::FloatingStatusBit(bit))
        | (Location::FloatingStatusBit(bit), Location::FloatingStatusField(field)) => {
            if bit.value() / 4 == *field {
                Overlapping
            } else {
                Disjoint
            }
        }
        (
            Location::SpecialPurposeRegister(SpecialPurposeRegister::Xer),
            Location::IntegerExceptionField(_),
        )
        | (
            Location::IntegerExceptionField(_),
            Location::SpecialPurposeRegister(SpecialPurposeRegister::Xer),
        ) => Overlapping,
        (Location::Implicit(ImplicitState::SegmentRegisters), Location::SegmentRegister(_))
        | (Location::SegmentRegister(_), Location::Implicit(ImplicitState::SegmentRegisters)) => {
            Overlapping
        }
        (Location::QuantizationRegister(left), Location::SpecialPurposeRegister(right))
        | (Location::SpecialPurposeRegister(right), Location::QuantizationRegister(left)) => {
            if quantization_spr(*left) == *right {
                Same
            } else {
                Disjoint
            }
        }
        (Location::Memory(left), Location::Memory(right)) => memory_relation(*left, *right),
        _ => Disjoint,
    }
}

// Gekko p. 2-7 and 750CL §2.1.1. The user selectors give read-only
// access to these seven registers. Keep the selector in the instruction.
fn supervisor_view(register: SpecialPurposeRegister) -> SpecialPurposeRegister {
    use SpecialPurposeRegister::*;
    match register {
        UserMonitorModeControl0 => MonitorModeControl0,
        UserMonitorModeControl1 => MonitorModeControl1,
        UserPerformanceMonitorCounter1 => PerformanceMonitorCounter1,
        UserPerformanceMonitorCounter2 => PerformanceMonitorCounter2,
        UserPerformanceMonitorCounter3 => PerformanceMonitorCounter3,
        UserPerformanceMonitorCounter4 => PerformanceMonitorCounter4,
        UserSampledInstructionAddress => SampledInstructionAddress,
        other => other,
    }
}

fn quantization_spr(register: QuantizationRegister) -> SpecialPurposeRegister {
    match register.value() {
        0 => SpecialPurposeRegister::GraphicsQuantization0,
        1 => SpecialPurposeRegister::GraphicsQuantization1,
        2 => SpecialPurposeRegister::GraphicsQuantization2,
        3 => SpecialPurposeRegister::GraphicsQuantization3,
        4 => SpecialPurposeRegister::GraphicsQuantization4,
        5 => SpecialPurposeRegister::GraphicsQuantization5,
        6 => SpecialPurposeRegister::GraphicsQuantization6,
        7 => SpecialPurposeRegister::GraphicsQuantization7,
        _ => unreachable!("quantization register is bounded"),
    }
}

fn time_base(location: &Location) -> Option<TimeBaseRegister> {
    use SpecialPurposeRegister::*;
    match *location {
        Location::TimeBase(half) => Some(half),
        Location::SpecialPurposeRegister(TimeBaseLowerRead | TimeBaseLowerWrite) => {
            Some(TimeBaseRegister::Lower)
        }
        Location::SpecialPurposeRegister(TimeBaseUpperRead | TimeBaseUpperWrite) => {
            Some(TimeBaseRegister::Upper)
        }
        _ => None,
    }
}

// One bit per byte, starting at the high byte of r0. String operands
// wrap through r0, while multiple transfers end at r31.
fn register_bytes(location: &Location) -> Option<u128> {
    let (first, len) = match *location {
        Location::GeneralRegister(r) => (r, 4),
        Location::GeneralRegisterRange { first, byte_len } => (first, byte_len),
        _ => return None,
    };
    let mask = u128::MAX.checked_shr(128u32.checked_sub(len.into())?)?;
    Some(mask.rotate_left(4 * u32::from(first.value())))
}

fn address_parts(address: MemoryAddress) -> ([Option<GeneralRegister>; 2], i16) {
    match address {
        MemoryAddress::BaseOffset { base, offset } => ([None, base], offset),
        MemoryAddress::BaseIndex { base, index } => {
            let mut terms = [base, Some(index)];
            terms.sort_unstable();
            (terms, 0)
        }
    }
}

fn memory_relation(a: MemoryLocation, b: MemoryLocation) -> StorageRelation {
    use StorageRelation::*;
    let (base, x) = address_parts(a.address);
    let (other, y) = address_parts(b.address);
    if base != other {
        return Unknown;
    }
    if x == y && a.width == b.width {
        return Same;
    }
    let low = (base == [None, None]).then_some(0);
    // Table 2-20: 8-bit and 16-bit integers or 32-bit floats. Only
    // accesses that use the very same GQR field share an element size.
    let options = |width| match width {
        MemoryWidth::Quantized { width, source } => {
            let n = if width == PairedSingleWidth::Pair {
                2
            } else {
                1
            };
            (Some(source), [n, 2 * n, 4 * n])
        }
        MemoryWidth::Known(n) | MemoryWidth::Sequence(n) => (None, [n, 0, 0]),
        MemoryWidth::CacheBlock => (None, [32, 0, 0]),
        MemoryWidth::XerSelectedSequence => (None, [0; 3]),
    };
    let span = |displacement, width, kind| RelativeBytes {
        displacement,
        width,
        selection: if kind == MemoryWidth::CacheBlock {
            ByteSelection::Aligned
        } else {
            ByteSelection::Contiguous
        },
    };
    let (left, sizes) = options(a.width);
    let (right, others) = options(b.width);
    let mut result = None;
    for (i, size) in sizes.into_iter().enumerate().filter(|(_, n)| *n > 0) {
        for (j, n) in others.into_iter().enumerate().filter(|(_, n)| *n > 0) {
            if left.is_some() && left == right && i != j {
                continue;
            }
            let relation = span(x, size, a.width).relation(span(y, n, b.width), low);
            if result.is_some_and(|previous| previous != relation) {
                return Unknown;
            }
            result = Some(relation);
        }
    }
    result.unwrap_or(Unknown)
}
