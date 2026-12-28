//! Intel 80386 PRM §§16.2, 16.4, CALL and Jcc.
use i386::{CodeMode, Operand, Operation, Prefix, PrefixSequence, RelativeDisplacement};

fn overridden(mode: CodeMode, op: Operation, d: RelativeDisplacement) -> i386::Instruction {
    i386::Instruction::new(
        mode,
        PrefixSequence::new(vec![Prefix::OperandSizeOverride]).unwrap(),
        op,
        vec![Operand::Relative(d)],
    )
    .unwrap()
}

// The last byte of the instruction must fit the source window, even
// when the effective operand width differs from the code default.
fn encoding<const N: usize>(
    at: i386::CodeLocation,
    mode: CodeMode,
    result: Result<typed_isa_core::InstructionBytes, i386::EncodeError>,
    expected: [u8; N],
) {
    let limit: u64 = if mode == CodeMode::Code16 {
        1 << 16
    } else {
        1 << 32
    };
    if u64::from(at.offset()) + N as u64 > limit {
        assert!(
            matches!(result, Err(i386::EncodeError::LocationOverflow { location, mode: m })
            if location == at && m == mode)
        );
    } else {
        assert_eq!(result.unwrap().as_slice(), expected.as_slice());
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn call32_from_code16() {
    use i386::{AddressSize, CodeLocation, I386Code16, OperandSize};
    use typed_isa_core::TypedIsa;
    let at = CodeLocation::new(kani::any(), kani::any());
    let d: i32 = kani::any();
    let mode = CodeMode::Code16;
    let op = overridden(mode, Operation::Call, RelativeDisplacement::Doubleword(d));
    assert_eq!(
        op.prefixes().effective_operand_size(mode),
        OperandSize::Doubleword
    );
    assert_eq!(
        op.prefixes().effective_address_size(mode),
        AddressSize::Bits16
    );
    let [a, b, c, e] = d.to_le_bytes();
    encoding(
        at,
        mode,
        I386Code16::encode_one(&op, &at),
        [0x66, 0xe8, a, b, c, e],
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn jcc16_from_code32() {
    use i386::{AddressSize, CodeLocation, I386Code32, OperandSize};
    use typed_isa_core::TypedIsa;
    let at = CodeLocation::new(kani::any(), kani::any());
    let d: i8 = kani::any();
    let mode = CodeMode::Code32;
    let cc = kani::any::<u8>() & 15;
    let cond = condition(cc);
    let op = overridden(
        mode,
        Operation::ConditionalJump(cond),
        RelativeDisplacement::Byte(d),
    );
    assert_eq!(
        op.prefixes().effective_operand_size(mode),
        OperandSize::Word
    );
    assert_eq!(
        op.prefixes().effective_address_size(mode),
        AddressSize::Bits32
    );
    encoding(
        at,
        mode,
        I386Code32::encode_one(&op, &at),
        [0x66, 0x70 | cc, d as u8],
    );
}

fn condition(cc: u8) -> i386::Condition {
    use i386::Condition::*;
    [
        Overflow,
        NotOverflow,
        Below,
        NotBelow,
        Equal,
        NotEqual,
        BelowOrEqual,
        Above,
        Sign,
        NotSign,
        Parity,
        NotParity,
        Less,
        GreaterOrEqual,
        LessOrEqual,
        Greater,
    ][usize::from(cc)]
}

#[kani::proof]
fn intel_stack_regions() {
    use i386::{
        AddressSize::*, I386Code32, Location, MemoryExtent, MemoryLocation, OffsetAddress,
        SegmentRegister, SegmentSelection,
    };
    use typed_isa_core::StaticSemantics;
    let wide: bool = kani::any();
    let size = if wide { Bits32 } else { Bits16 };
    let region = |(d, n)| {
        Location::Memory(MemoryLocation {
            segment: SegmentSelection::Register(SegmentRegister::Ss),
            offset: if d == 0 {
                OffsetAddress::Stack(size)
            } else {
                OffsetAddress::StackRelative {
                    size,
                    displacement: d,
                }
            },
            extent: MemoryExtent::KnownBytes(n),
        })
    };
    crate::stack_regions(wide, |a, b| {
        I386Code32::storage_relation(&region(a), &region(b))
    });
}
