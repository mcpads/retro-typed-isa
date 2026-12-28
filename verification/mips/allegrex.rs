//! MIPS integer formats with the Allegrex extensions (PSP Hardware
//! Manual CPU profile). PSPDEV gas 1bf9b3f9 independently assigns the
//! CLZ/CLO, multiply-accumulate, MIN/MAX, rotate and bit op selectors.
//! The fourteen CACHE operations use the CPU manual's function table.
use super::{PC, check, jump, primary, relative, vfpu};
use allegrex::{self as p, Allegrex, GeneralRegister as G, Instruction as I};
use typed_isa_core::TypedIsa;

fn special(word: u32, left: G, right: G) -> Option<I> {
    use p::AccumulateOperation::*;
    use p::MultiplyDivideOperation::*;
    use p::ShiftOperation::*;
    use p::SpecialRegister::*;
    use p::ThreeRegisterOperation::*;
    let dest = G::new(((word >> 11) % 32) as u8).unwrap();
    let sa = ((word >> 6) % 32) as u8;
    let fixed = |operation| I::ShiftImmediate {
        operation,
        destination: dest,
        source: right,
        amount: sa,
    };
    let variable = |operation| I::ShiftVariable {
        operation,
        destination: dest,
        source: right,
        amount_register: left,
    };
    let three = |operation| I::ThreeRegister {
        operation,
        destination: dest,
        left,
        right,
    };
    let zero = G::ZERO;
    let fun = word % 64;
    Some(match fun {
        0 if word == 0 => I::Nop,
        0 if left == zero => fixed(LeftLogical),
        2 if left == zero => fixed(RightLogical),
        2 if left == G::new(1).unwrap() => fixed(RotateRight),
        3 if left == zero => fixed(RightArithmetic),
        6 if sa == 1 => variable(RotateRight),
        12 => I::SystemCall { code: word / 64 },
        13 => I::Break { code: word / 64 },
        15 if word == 15 => I::Synchronize,
        _ if sa != 0 => return None,
        4 => variable(LeftLogical),
        6 => variable(RightLogical),
        7 => variable(RightArithmetic),
        8 if right == zero && dest == zero => I::JumpRegister {
            source: left,
            link: None,
        },
        9 if right == zero => I::JumpRegister {
            source: left,
            link: Some(dest),
        },
        10 | 11 => {
            use p::ConditionalMoveCondition::*;
            I::ConditionalMove {
                condition: if fun == 10 { Zero } else { Nonzero },
                destination: dest,
                source: left,
                condition_register: right,
            }
        }
        16 | 18 if left == zero && right == zero => I::MoveFromSpecial {
            source: if fun == 16 { Hi } else { Lo },
            destination: dest,
        },
        17 | 19 if right == zero && dest == zero => I::MoveToSpecial {
            source: left,
            destination: if fun == 17 { Hi } else { Lo },
        },
        22 | 23 if right == zero => {
            use p::BitCountOperation::*;
            I::BitCount {
                operation: if fun == 22 { LeadingZeros } else { LeadingOnes },
                destination: dest,
                source: left,
            }
        }
        24..=27 if dest == zero => I::MultiplyDivide {
            operation: [Multiply, MultiplyUnsigned, Divide, DivideUnsigned][(fun - 24) as usize],
            left,
            right,
        },
        28 | 29 | 46 | 47 if dest == zero => {
            let operation = match fun {
                28 => MultiplyAdd,
                29 => MultiplyAddUnsigned,
                46 => MultiplySubtract,
                47 => MultiplySubtractUnsigned,
                _ => unreachable!(),
            };
            I::Accumulate {
                operation,
                left,
                right,
            }
        }
        32 => three(Add),
        33 => three(AddUnsigned),
        34 => three(Subtract),
        35 => three(SubtractUnsigned),
        36 => three(And),
        37 => three(Or),
        38 => three(ExclusiveOr),
        39 => three(Nor),
        42 => three(SetLessThan),
        43 => three(SetLessThanUnsigned),
        44 => three(Maximum),
        45 => three(Minimum),
        _ => return None,
    })
}

fn fields(low: u16, s: G, t: G) -> Option<I> {
    use p::BitFieldOperation::*;
    use p::ByteTransformOperation::*;
    let d = (low / 2048) as u8;
    let position = ((low / 64) % 32) as u8;
    Some(match low % 64 {
        // EXT stores size-1, INS stores the last bit position.
        0 if d + position < 32 => I::BitField {
            operation: Extract,
            source: s,
            destination: t,
            position,
            size: d + 1,
        },
        4 if d >= position => I::BitField {
            operation: Insert,
            source: s,
            destination: t,
            position,
            size: d - position + 1,
        },
        32 if s == G::ZERO => {
            let operation = match position {
                2 => SwapBytesWithinHalfwords,
                3 => SwapBytesWithinWord,
                16 => SignExtendByte,
                20 => ReverseBits,
                24 => SignExtendHalfword,
                _ => return None,
            };
            I::ByteTransform {
                operation,
                source: t,
                destination: G::new(d).unwrap(),
            }
        }
        _ => return None,
    })
}

fn cache(n: u32) -> Option<p::CacheOperation> {
    use p::CacheOperation::*;
    Some(match n {
        4 => IndexInvalidateInstruction,
        6 => IndexUnlockInstruction,
        8 => HitInvalidateInstruction,
        10 => FillInstruction,
        11 => FillAndLockInstruction,
        20 => IndexWritebackInvalidateData,
        22 => IndexUnlockData,
        24 => CreateDirtyExclusiveData,
        25 => HitInvalidateData,
        26 => HitWritebackData,
        27 => HitWritebackInvalidateData,
        28 => CreateDirtyExclusiveAndLockData,
        30 => FillData,
        31 => FillAndLockData,
        _ => return None,
    })
}

fn expected(word: u32, s: u32, t: u32, low: u16) -> Option<I> {
    use p::EqualityCondition::*;
    use p::ImmediateArithmeticOperation::*;
    use p::LogicalImmediateOperation::*;
    use p::MemoryOperation::*;
    use p::SignCondition::*;
    let op = word >> 26;
    let left = G::new(s as u8).unwrap();
    let right = G::new(t as u8).unwrap();
    let target = relative(low);
    let sign = |condition, likely, link| I::SignBranch {
        condition,
        likely,
        link,
        source: left,
        target,
    };
    let offset = low as i16;
    let imm = |operation| I::ImmediateArithmetic {
        operation,
        destination: right,
        source: left,
        immediate: offset,
    };
    let logic = |operation| I::LogicalImmediate {
        operation,
        destination: right,
        source: left,
        immediate: low,
    };
    let mem = |operation| I::Memory {
        operation,
        register: right,
        base: left,
        offset,
    };
    Some(match op {
        0 => return special(word, left, right),
        1 if matches!(t,0..=3|16..=19) => sign(
            if t % 2 == 0 {
                LessThanZero
            } else {
                GreaterThanOrEqualZero
            },
            t & 2 != 0,
            t >= 16,
        ),
        2 | 3 => I::Jump {
            link: op == 3,
            target: jump(word),
        },
        4 | 5 | 20 | 21 => I::EqualityBranch {
            condition: if op % 2 == 0 { Equal } else { NotEqual },
            likely: op >= 20,
            left,
            right,
            target,
        },
        6 | 22 if t == 0 => sign(LessThanOrEqualZero, op == 22, false),
        7 | 23 if t == 0 => sign(GreaterThanZero, op == 23, false),
        8 => imm(Add),
        9 => imm(AddUnsigned),
        10 => imm(SetLessThan),
        11 => imm(SetLessThanUnsigned),
        12 => logic(And),
        13 => logic(Or),
        14 => logic(ExclusiveOr),
        15 if s == 0 => I::LoadUpperImmediate {
            destination: right,
            immediate: low,
        },
        16 if word == 0x4200_0018 => I::ExceptionReturn,
        16 if matches!(s, 0 | 4) && low % 2048 == 0 => I::SystemControlTransfer {
            to_control: s == 4,
            general: right,
            control: p::SystemControlRegister::new((low / 2048) as u8).unwrap(),
        },
        31 => return fields(low, left, right),
        32 => mem(LoadByte),
        33 => mem(LoadHalfword),
        34 => mem(LoadWordLeft),
        35 => mem(LoadWord),
        36 => mem(LoadByteUnsigned),
        37 => mem(LoadHalfwordUnsigned),
        38 => mem(LoadWordRight),
        40 => mem(StoreByte),
        41 => mem(StoreHalfword),
        42 => mem(StoreWordLeft),
        43 => mem(StoreWord),
        46 => mem(StoreWordRight),
        47 => I::Cache {
            operation: cache(t)?,
            base: left,
            offset,
        },
        48 => mem(LoadLinked),
        56 => mem(StoreConditional),
        49 | 57 => I::FloatingMemory {
            store: op == 57,
            floating: p::FloatingRegister::new(t as u8).unwrap(),
            base: left,
            offset,
        },
        _ => return None,
    })
}

pub(crate) fn cpu(full: bool) {
    for op in 0..64 {
        if op == 17 || vfpu::PRIMARY.contains(&op) {
            continue;
        }
        primary(op, full || matches!(op, 0 | 16 | 31), |word, s, t, low| {
            let bytes = word.to_le_bytes();
            if let Some(i) = expected(word, s, t, low) {
                check::<Allegrex>(PC, &bytes, i);
            } else {
                let result = Allegrex::decode_one(&bytes, &PC);
                assert!(result.is_err(), "{word:08x} {result:?}");
            }
        });
    }
}
