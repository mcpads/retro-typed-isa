//! Intel 80386 PRM chapter 17, ADD /0, LOCK, ModR/M and SIB.
//! Construction must produce the complete specified representation.
//! Emission starts from that representation with fresh symbolic fields.
use super::*;
use CodeMode::{Code16, Code32};
use SegmentRegister::Fs;

fn args(d: i32, x: u32) -> Vec<Operand> {
    let mut args = Vec::with_capacity(2);
    args.push(memory(d));
    args.push(Operand::Immediate(Immediate::Doubleword(x)));
    args
}

fn memory(d: i32) -> Operand {
    let a = EffectiveAddress::Bits32 {
        base: Some(Register32::Ebp),
        index: Some(ScaledIndex::new(Register32::Esi, Scale::Four).unwrap()),
        displacement: Displacement::Doubleword(d),
        uses_sib: true,
    };
    Operand::Memory(MemoryOperand::new(MemoryWidth::Doubleword, Some(Fs), a))
}

fn prefixes<const SMALL: bool>() -> PrefixSequence {
    let mut v = Vec::with_capacity(if SMALL { 4 } else { 2 });
    if SMALL {
        v.push(Prefix::Lock);
        v.push(Prefix::Segment(Fs));
        v.push(Prefix::AddressSizeOverride);
        v.push(Prefix::OperandSizeOverride);
    } else {
        v.push(Prefix::Segment(Fs));
        v.push(Prefix::Lock);
    }
    PrefixSequence::new(v).unwrap()
}

fn expected(d: i32) -> Encoding {
    // /0, mod=10, r/m=100. scale=10, index=110 and base=101.
    Encoding {
        opcode: OpcodeEncoding::Primary(0x81),
        modrm: Some(ModRmEncoding {
            byte: 0x84,
            sib: Some(0xb5),
            displacement: Displacement::Doubleword(d),
        }),
        tail: TailEncoding::Value {
            operand: 1,
            width: ValueWidth::Doubleword,
        },
    }
}

fn construct<const SMALL: bool>() {
    let d = kani::any::<i32>();
    let x = kani::any::<u32>();
    let cs = if SMALL { Code16 } else { Code32 };
    let op = Operation::Binary(BinaryOperation::Add);
    let value = Instruction::new(cs, prefixes::<SMALL>(), op, args(d, x)).unwrap();
    // All fields. Explicit destructuring rejects an unexamined new field.
    let Instruction {
        code_mode,
        prefixes,
        operation,
        operands,
        encoding,
    } = value;
    assert!(code_mode == cs && operation == op);
    assert!(encoding == expected(d));
    let pre = prefixes.as_slice();
    if SMALL {
        assert!(pre.len() == 4 && pre[0] == Prefix::Lock && pre[1] == Prefix::Segment(Fs));
        assert!(pre[2] == Prefix::AddressSizeOverride && pre[3] == Prefix::OperandSizeOverride);
    } else {
        assert!(pre.len() == 2 && pre[0] == Prefix::Segment(Fs) && pre[1] == Prefix::Lock);
    }
    assert!(operands.len() == 2);
    // Check the public fields without constructing another memory operand.
    let Operand::Memory(mem) = operands[0] else {
        panic!("expected memory");
    };
    assert!(mem.width() == MemoryWidth::Doubleword && mem.segment() == Some(SegmentRegister::Fs));
    let EffectiveAddress::Bits32 {
        base: Some(Register32::Ebp),
        index: Some(index),
        displacement: Displacement::Doubleword(delta),
        uses_sib: true,
    } = mem.address()
    else {
        panic!("incorrect SIB, base, or displacement class");
    };
    assert!(delta == d && index.register() == Register32::Esi && index.scale() == Scale::Four);
    assert!(operands[1] == Operand::Immediate(Immediate::Doubleword(x)));
}

fn emit<const SMALL: bool>() {
    let d = kani::any::<i32>();
    let x = kani::any::<u32>();
    let value = Instruction {
        code_mode: if SMALL { Code16 } else { Code32 },
        prefixes: prefixes::<SMALL>(),
        operation: Operation::Binary(BinaryOperation::Add),
        operands: args(d, x),
        encoding: expected(d),
    };
    let bytes = encode_bytes(&value).unwrap();
    let b = if SMALL {
        assert!(bytes.len() == 15);
        assert!(bytes[0] == 0xf0 && bytes[1] == 0x64 && bytes[2] == 0x67 && bytes[3] == 0x66);
        &bytes[4..]
    } else {
        assert!(bytes.len() == 13);
        assert!(bytes[0] == 0x64 && bytes[1] == 0xf0);
        &bytes[2..]
    };
    assert!(b.len() == 11);
    assert!(b[0] == 0x81 && b[1] == 0x84 && b[2] == 0xb5);
    assert!(i32::from_le_bytes([b[3], b[4], b[5], b[6]]) == d);
    assert!(u32::from_le_bytes([b[7], b[8], b[9], b[10]]) == x);
}

#[kani::proof]
#[kani::unwind(5)]

fn construct16() {
    construct::<true>()
}

#[kani::proof]
#[kani::unwind(5)]

fn construct32() {
    construct::<false>()
}

#[kani::proof]
#[kani::unwind(5)]

fn emit16() {
    emit::<true>()
}

#[kani::proof]
#[kani::unwind(5)]

fn emit32() {
    emit::<false>()
}
