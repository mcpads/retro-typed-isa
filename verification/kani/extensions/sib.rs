//! Intel 80386 PRM §§2.5, 16, 17, ADD and LOCK.
//! Cross 32-bit displacement and immediate at 13 and 15 bytes.
//! The address includes a scale-4 SIB with EBP as the base.
//! Instruction data follow FS (overriding SS), independent of code size.
use i386::{
    BinaryOperation,
    CodeMode::{self, Code16, Code32},
    Displacement, EffectiveAddress, Immediate, MemoryOperand, MemoryWidth, Operand, Operation,
    Prefix,
    Register32::{Ebp, Esi},
    Scale, ScaledIndex,
    SegmentRegister::Fs,
    decode_bytes,
};

// Compare every byte explicitly so that CBMC need not unwind C memcmp.
// Unwinding assertions remain enabled for all library calls.
fn exact(got: &[u8], expected: &[u8]) {
    assert_eq!(got.len(), expected.len());
    macro_rules! compare {
        ($($i:literal),+) => { $(assert_eq!(got[$i], expected[$i]);)+ };
    }
    assert!(matches!(got.len(), 13 | 15));
    compare!(0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12);
    if got.len() == 15 {
        compare!(13, 14);
    }
}

fn address(d: i32) -> EffectiveAddress {
    EffectiveAddress::Bits32 {
        base: Some(Ebp),
        index: Some(ScaledIndex::new(Esi, Scale::Four).unwrap()),
        displacement: Displacement::Doubleword(d),
        uses_sib: true,
    }
}

fn check(mode: CodeMode, prefixes: &[Prefix], bytes: &[u8], d: i32, x: u32) {
    let op = Operation::Binary(BinaryOperation::Add);
    let mem = Operand::Memory(MemoryOperand::new(
        MemoryWidth::Doubleword,
        Some(Fs),
        address(d),
    ));
    let imm = Operand::Immediate(Immediate::Doubleword(x));
    let decoded = decode_bytes(bytes, mode).unwrap();
    let got = decoded.instruction();
    exact(decoded.source_bytes(), bytes);
    assert!(got.code_mode() == mode && got.operation() == op);
    assert!(got.prefixes().as_slice() == prefixes);
    assert_eq!(got.operands().len(), 2);
    assert!(got.operands()[0] == mem && got.operands()[1] == imm);
}

// All four distinct prefix classes. Default 16-bit CS.
#[kani::proof]
#[kani::unwind(6)]
fn decode16() {
    let d: i32 = kani::any();
    let x: u32 = kani::any();
    let [d0, d1, d2, d3] = d.to_le_bytes();
    let [x0, x1, x2, x3] = x.to_le_bytes();
    check(
        Code16,
        &[
            Prefix::Lock,
            Prefix::Segment(Fs),
            Prefix::AddressSizeOverride,
            Prefix::OperandSizeOverride,
        ],
        &[
            0xf0, 0x64, 0x67, 0x66, 0x81, 0x84, 0xb5, d0, d1, d2, d3, x0, x1, x2, x3,
        ],
        d,
        x,
    );
}

// Same displacement/immediate pair. Native 32-bit CS needs only two prefixes.
#[kani::proof]
#[kani::unwind(4)]
fn decode32() {
    let d: i32 = kani::any();
    let x: u32 = kani::any();
    let [d0, d1, d2, d3] = d.to_le_bytes();
    let [x0, x1, x2, x3] = x.to_le_bytes();
    check(
        Code32,
        &[Prefix::Segment(Fs), Prefix::Lock],
        &[0x64, 0xf0, 0x81, 0x84, 0xb5, d0, d1, d2, d3, x0, x1, x2, x3],
        d,
        x,
    );
}
