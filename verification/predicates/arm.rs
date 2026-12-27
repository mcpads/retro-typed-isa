//! ARM7TDMI Table 4-2. Bit i specifies NZCV=i. Lean proves these masks
//! against the Boolean formulas and distinguishes all fifteen conditions.
use arm7tdmi::{
    ArmInstruction, Condition, DataOperation, Operand2, RotatedImmediate, decode_arm_bytes,
    encode_arm_bytes,
};

pub const MASKS: [u16; 15] = [
    0xf0f0, 0x0f0f, 0xcccc, 0x3333, 0xff00, 0x00ff, 0xaaaa, 0x5555, 0x0c0c, 0xf3f3, 0xaa55, 0x55aa,
    0x0a05, 0xf5fa, 0xffff,
];

pub fn mov(field: u32, operand: u32) -> Condition {
    let bytes = ((field << 28) | 0x03a0_2000 | operand).to_le_bytes();
    let Ok(
        op @ ArmInstruction::DataProcessing {
            condition,
            operation: DataOperation::Move,
            set_flags: false,
            destination,
            first,
            second: Operand2::Immediate(value),
        },
    ) = decode_arm_bytes(&bytes)
    else {
        panic!("legal MOV immediate must decode");
    };
    assert_eq!(destination.index(), 2);
    assert_eq!(first.index(), 0);
    assert_eq!(
        value,
        RotatedImmediate::new(operand as u8, 2 * (operand >> 8) as u8).unwrap()
    );
    assert_eq!(encode_arm_bytes(&op).unwrap(), bytes);
    condition
}

pub fn taken(condition: Condition, nzcv: u8) -> bool {
    use Condition::*;
    let n = nzcv & 8 != 0;
    let z = nzcv & 4 != 0;
    let c = nzcv & 2 != 0;
    let v = nzcv & 1 != 0;
    match condition {
        Equal => z,
        NotEqual => !z,
        CarrySet => c,
        CarryClear => !c,
        Negative => n,
        PositiveOrZero => !n,
        Overflow => v,
        NoOverflow => !v,
        UnsignedHigher => c && !z,
        UnsignedLowerOrSame => !c || z,
        SignedGreaterOrEqual => n == v,
        SignedLessThan => n != v,
        SignedGreaterThan => !z && n == v,
        SignedLessOrEqual => z || n != v,
        Always => true,
    }
}
