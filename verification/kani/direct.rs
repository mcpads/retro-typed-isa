//! Toshiba CPU900H-42..46 and -158..171. Each 24-bit direct address
//! precedes a constant selector and a separate immediate or address.
//! Both little-endian fields vary independently. No production selector
//! or decoder is used to produce the expected instruction or bytes.
use tlcs900h::{
    ArithmeticOperation as Alu, DestinationMemoryInstruction as Store,
    DestinationMemoryOperation as Write,
    Instruction::{self as I, DestinationMemory, SourceMemory},
    MemoryAddress::Direct24,
    OperandSize::{Byte, Word},
    SourceMemoryInstruction as Read, SourceMemoryOperation as Load, Tlcs900H,
};
use typed_isa_core::TypedIsa;

// Kani keeps unwinding and unsupported-construct checks enabled.
// Compare the exact lengths as well as each byte of both forms.
fn compare(got: &[u8], want: &[u8]) {
    assert_eq!(got.len(), want.len());
    assert!(matches!(want.len(), 6 | 7));
    macro_rules! same {
        ($($i:literal),+) => { $(assert_eq!(got[$i], want[$i]);)+ };
    }
    same!(0, 1, 2, 3, 4, 5);
    if want.len() == 7 {
        same!(6);
    }
}

fn pair(raw: &[u8], op: I) {
    let d = Tlcs900H::decode_one(raw, &0).unwrap();
    assert!(*d.instruction() == op);
    compare(d.source().as_slice(), raw);
    let e = Tlcs900H::encode_one(&op, &0).unwrap();
    compare(e.as_slice(), raw);
}

fn address() -> (u32, [u8; 3]) {
    let a = kani::any::<u32>() & 0x00ff_ffff;
    (a, [a as u8, (a >> 8) as u8, (a >> 16) as u8])
}

#[kani::proof]
#[kani::unwind(4)]
fn byte_source24() {
    let (address, [a, b, c]) = address();
    let other: u16 = kani::any();
    let [l, h] = other.to_le_bytes();
    pair(
        &[0xc2, a, b, c, 0x19, l, h],
        SourceMemory(Load {
            source: Direct24(address),
            size: Byte,
            instruction: Read::LoadToDirect16(other),
        }),
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn byte_destination24() {
    let (address, [a, b, c]) = address();
    let other: u16 = kani::any();
    let [l, h] = other.to_le_bytes();
    pair(
        &[0xf2, a, b, c, 0x14, l, h],
        DestinationMemory(Write {
            destination: Direct24(address),
            instruction: Store::LoadFromDirect16Byte(other),
        }),
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn immediate_byte() {
    let (address, [a, b, c]) = address();
    let x: u8 = kani::any();
    pair(
        &[0xf2, a, b, c, 0x00, x],
        DestinationMemory(Write {
            destination: Direct24(address),
            instruction: Store::LoadImmediateByte(x),
        }),
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn immediate_word() {
    let (n, [a, b, c]) = address();
    let value: u16 = kani::any();
    let [l, h] = value.to_le_bytes();
    pair(
        &[0xf2, a, b, c, 2, l, h],
        DestinationMemory(Write {
            destination: Direct24(n),
            instruction: Store::LoadImmediateWord(value),
        }),
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn word_source24() {
    let (n, [a, b, c]) = address();
    let direct: u16 = kani::any();
    let [l, h] = direct.to_le_bytes();
    pair(
        &[0xd2, a, b, c, 0x19, l, h],
        SourceMemory(Load {
            source: Direct24(n),
            size: Word,
            instruction: Read::LoadToDirect16(direct),
        }),
    );
}

#[kani::proof]
#[kani::unwind(4)]
fn word_destination24() {
    let (n, [a, b, c]) = address();
    let direct: u16 = kani::any();
    let [l, h] = direct.to_le_bytes();
    pair(
        &[0xf2, a, b, c, 0x16, l, h],
        DestinationMemory(Write {
            destination: Direct24(n),
            instruction: Store::LoadFromDirect16Word(direct),
        }),
    );
}

fn arithmetic<const BYTE: bool>(selector: u8, operation: Alu) {
    let (address, [a, b, c]) = address();
    let x = if BYTE {
        u16::from(kani::any::<u8>())
    } else {
        kani::any::<u16>()
    };
    let [l, h] = x.to_le_bytes();
    let op = SourceMemory(Load {
        source: Direct24(address),
        size: if BYTE { Byte } else { Word },
        instruction: Read::ArithmeticImmediate {
            operation,
            value: u32::from(x),
        },
    });
    if BYTE {
        pair(&[0xc2, a, b, c, selector, l], op);
    } else {
        pair(&[0xd2, a, b, c, selector, l, h], op);
    }
}

// CPU900H-170, row 3 columns 8 through F. Split by constant selector
// so that neither operation is inferred from a production-code table.
macro_rules! operation {
    ($name:ident, $byte:literal, $selector:literal, $op:ident) => {
        #[kani::proof]
        #[kani::unwind(4)]
        fn $name() {
            arithmetic::<$byte>($selector, Alu::$op);
        }
    };
}
operation!(add_b, true, 0x38, Add);
operation!(adc_b, true, 0x39, AddCarry);
operation!(sub_b, true, 0x3a, Subtract);
operation!(sbc_b, true, 0x3b, SubtractCarry);
operation!(and_b, true, 0x3c, And);
operation!(xor_b, true, 0x3d, Xor);
operation!(or_b, true, 0x3e, Or);
operation!(cp_b, true, 0x3f, Compare);
operation!(add_w, false, 0x38, Add);
operation!(adc_w, false, 0x39, AddCarry);
operation!(sub_w, false, 0x3a, Subtract);
operation!(sbc_w, false, 0x3b, SubtractCarry);
operation!(and_w, false, 0x3c, And);
operation!(xor_w, false, 0x3d, Xor);
operation!(or_w, false, 0x3e, Or);
operation!(cp_w, false, 0x3f, Compare);
