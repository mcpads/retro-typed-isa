//! NEC U10504, Figs. 1-9 and 16-1. COP1 arithmetic and transfers
//! are a separate product in modes/vr.rs. The address has a nonzero
//! upper half, and its delay slot is in the next 256 MiB region.
use super::{check, primary};
use typed_isa_core::TypedIsa;
use vr4300::{
    self as v, GeneralRegister as G, Instruction as I, Vr4300Fr0 as Paired, Vr4300Fr1 as Wide,
};

const PC: u64 = 0xffff_ffff_8fff_fffc;
const NEXT: u64 = 0xffff_ffff_9000_0000;

fn trap(n: u32) -> Option<v::TrapCondition> {
    use v::TrapCondition::*;
    Some(match n {
        0 => GreaterThanOrEqual,
        1 => GreaterThanOrEqualUnsigned,
        2 => LessThan,
        3 => LessThanUnsigned,
        4 => Equal,
        6 => NotEqual,
        _ => return None,
    })
}

fn special(word: u32, left: G, right: G) -> Option<I> {
    use v::ShiftOperation::*;
    use v::SpecialRegister::{Hi, Lo};
    use v::ThreeRegisterOperation::*;
    let destination = G::new(((word >> 11) % 32) as u8).unwrap();
    let shift = ((word >> 6) % 32) as u8;
    let fixed = |operation, amount| I::ShiftImmediate {
        operation,
        destination,
        source: right,
        amount,
    };
    let var = |operation| I::ShiftVariable {
        operation,
        destination,
        source: right,
        amount_register: left,
    };
    let three = |operation| I::ThreeRegister {
        operation,
        destination,
        left,
        right,
    };
    let zero = G::ZERO;
    let fun = word % 64;
    Some(match fun {
        0 if left == zero => fixed(LeftLogical, shift),
        2 if left == zero => fixed(RightLogical, shift),
        3 if left == zero => fixed(RightArithmetic, shift),
        12 => I::SystemCall { code: word / 64 },
        13 => I::Breakpoint { code: word / 64 },
        15 if word == 15 => I::Synchronize,
        48..=55 => I::TrapRegister {
            condition: trap(fun - 48)?,
            left,
            right,
            code: ((word >> 6) % 1024) as u16,
        },
        56 | 60 if left == zero => fixed(
            DoublewordLeftLogical,
            shift + if fun == 60 { 32 } else { 0 },
        ),
        58 | 62 if left == zero => fixed(
            DoublewordRightLogical,
            shift + if fun == 62 { 32 } else { 0 },
        ),
        59 | 63 if left == zero => fixed(
            DoublewordRightArithmetic,
            shift + if fun == 63 { 32 } else { 0 },
        ),
        _ if shift != 0 => return None,
        4 => var(LeftLogical),
        6 => var(RightLogical),
        7 => var(RightArithmetic),
        8 if right == zero && destination == zero => I::JumpRegister {
            link: None,
            target: left,
        },
        9 if right == zero => I::JumpRegister {
            link: Some(destination),
            target: left,
        },
        16 | 18 if left == zero && right == zero => I::MoveFromSpecial {
            source: if fun == 16 { Hi } else { Lo },
            destination,
        },
        17 | 19 if right == zero && destination == zero => I::MoveToSpecial {
            source: left,
            destination: if fun == 17 { Hi } else { Lo },
        },
        20 => var(DoublewordLeftLogical),
        22 => var(DoublewordRightLogical),
        23 => var(DoublewordRightArithmetic),
        24..=31 if destination == zero => {
            use v::MultiplyDivideOperation::*;
            let operation = [
                Multiply,
                MultiplyUnsigned,
                Divide,
                DivideUnsigned,
                DoublewordMultiply,
                DoublewordMultiplyUnsigned,
                DoublewordDivide,
                DoublewordDivideUnsigned,
            ][(fun - 24) as usize];
            I::MultiplyDivide {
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
        44 => three(DoublewordAdd),
        45 => three(DoublewordAddUnsigned),
        46 => three(DoublewordSubtract),
        47 => three(DoublewordSubtractUnsigned),
        _ => return None,
    })
}

fn cp0(n: u8) -> Option<v::Cp0Register> {
    use v::Cp0Register::*;
    Some(match n {
        0 => Index,
        1 => Random,
        2 => EntryLo0,
        3 => EntryLo1,
        4 => Context,
        5 => PageMask,
        6 => Wired,
        8 => BadVirtualAddress,
        9 => Count,
        10 => EntryHi,
        11 => Compare,
        12 => Status,
        13 => Cause,
        14 => ExceptionProgramCounter,
        15 => ProcessorRevision,
        16 => Config,
        17 => LoadLinkedAddress,
        18 => WatchLo,
        19 => WatchHi,
        20 => ExtendedContext,
        26 => ParityError,
        27 => CacheError,
        28 => TagLo,
        29 => TagHi,
        30 => ErrorExceptionProgramCounter,
        _ => return None,
    })
}

fn cop(op: u32, s: u32, t: u32, low: u16, target: u64) -> Option<I> {
    use v::Coprocessor::{Coprocessor2, SystemControl};
    use v::CoprocessorBranchCondition::{False, True};
    use v::Cp0Operation::*;
    if s == 8 && t < 4 {
        return Some(I::CoprocessorBranch {
            coprocessor: if op == 16 {
                SystemControl
            } else {
                Coprocessor2
            },
            condition: if t % 2 == 0 { False } else { True },
            likely: t >= 2,
            target,
        });
    }
    if op == 16 && s == 16 && t == 0 {
        return Some(I::Cp0(match low {
            1 => ReadIndexedTlbEntry,
            2 => WriteIndexedTlbEntry,
            6 => WriteRandomTlbEntry,
            8 => ProbeTlb,
            24 => ReturnFromException,
            _ => return None,
        }));
    }
    if low % 2048 != 0 {
        return None;
    }
    let cpu = G::new(t as u8).unwrap();
    let d = (low / 2048) as u8;
    let doubleword = s % 2 == 1;
    let reg = || v::Coprocessor2Register::new(d).unwrap();
    let ctrl = || v::Coprocessor2ControlRegister::new(d).unwrap();
    // The CFCz and CTCz descriptions specifically exclude CP0.
    // The profile does not assign meanings to opaque CP2 functions.
    Some(match (op, s) {
        (16, 0 | 1) => I::MoveFromCp0 {
            doubleword,
            destination: cpu,
            source: cp0(d)?,
        },
        (16, 4 | 5) => I::MoveToCp0 {
            doubleword,
            source: cpu,
            destination: cp0(d)?,
        },
        (18, 0 | 1) => I::MoveFromCoprocessor2 {
            doubleword,
            destination: cpu,
            source: reg(),
        },
        (18, 4 | 5) => I::MoveToCoprocessor2 {
            doubleword,
            source: cpu,
            destination: reg(),
        },
        (18, 2) => I::MoveControlFromCoprocessor2 {
            destination: cpu,
            source: ctrl(),
        },
        (18, 6) => I::MoveControlToCoprocessor2 {
            source: cpu,
            destination: ctrl(),
        },
        _ => return None,
    })
}

fn expected(word: u32, s: u32, t: u32, low: u16) -> Option<I> {
    use v::ImmediateArithmeticOperation::*;
    use v::LogicalImmediateOperation::*;
    use v::MemoryOperation::*;
    use v::SignCondition::*;
    let op = word >> 26;
    let left = G::new(s as u8).unwrap();
    let right = G::new(t as u8).unwrap();
    let target = NEXT.wrapping_add_signed(i64::from(low as i16) * 4);
    let sign = |condition, likely, link| I::SignBranch {
        condition,
        likely,
        link,
        source: left,
        target,
    };
    let imm = |operation| I::ImmediateArithmetic {
        operation,
        destination: right,
        source: left,
        immediate: low as i16,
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
        offset: low as i16,
    };
    Some(match op {
        0 => return special(word, left, right),
        1 => match t {
            0..=3 | 16..=19 => sign(
                if t % 2 == 0 {
                    LessThanZero
                } else {
                    GreaterThanOrEqualZero
                },
                t & 2 != 0,
                t >= 16,
            ),
            8..=15 => I::TrapImmediate {
                condition: trap(t - 8)?,
                source: left,
                immediate: low as i16,
            },
            _ => return None,
        },
        2 | 3 => I::Jump {
            link: op == 3,
            target: NEXT + u64::from(word % (1 << 26)) * 4,
        },
        4 | 5 | 20 | 21 => I::EqualityBranch {
            condition: if op % 2 == 0 {
                v::EqualityCondition::Equal
            } else {
                v::EqualityCondition::NotEqual
            },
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
        16 | 18 => return cop(op, s, t, low, target),
        24 => imm(DoublewordAdd),
        25 => imm(DoublewordAddUnsigned),
        26 => mem(LoadDoublewordLeft),
        27 => mem(LoadDoublewordRight),
        32 => mem(LoadByte),
        33 => mem(LoadHalfword),
        34 => mem(LoadWordLeft),
        35 => mem(LoadWord),
        36 => mem(LoadByteUnsigned),
        37 => mem(LoadHalfwordUnsigned),
        38 => mem(LoadWordRight),
        39 => mem(LoadWordUnsigned),
        40 => mem(StoreByte),
        41 => mem(StoreHalfword),
        42 => mem(StoreWordLeft),
        43 => mem(StoreWord),
        44 => mem(StoreDoublewordLeft),
        45 => mem(StoreDoublewordRight),
        46 => mem(StoreWordRight),
        // CACHE preserves the entire suboperation field. A particular
        // cache implementation need not execute every selector.
        47 => I::Cache {
            operation: v::CacheOperation::new(t as u8).unwrap(),
            base: left,
            offset: low as i16,
        },
        48 => mem(LoadLinked),
        52 => mem(LoadLinkedDoubleword),
        55 => mem(LoadDoubleword),
        56 => mem(StoreConditional),
        60 => mem(StoreConditionalDoubleword),
        63 => mem(StoreDoubleword),
        49 | 50 | 53 | 54 | 57 | 58 | 61 | 62 => {
            use v::CoprocessorMemoryOperation::*;
            use v::CoprocessorMemoryRegister::*;
            let operation = match op {
                49 | 50 => LoadWord,
                53 | 54 => LoadDoubleword,
                57 | 58 => StoreWord,
                61 | 62 => StoreDoubleword,
                _ => unreachable!(),
            };
            let register = if op % 2 == 1 {
                FloatingPoint(v::FloatingRegister::new(t as u8).unwrap())
            } else {
                Coprocessor2(v::Coprocessor2Register::new(t as u8).unwrap())
            };
            I::CoprocessorMemory {
                operation,
                register,
                base: left,
                offset: low as i16,
            }
        }
        17 => unreachable!("COP1 is its own product"),
        _ => return None,
    })
}

pub(crate) fn vr4300(full: bool) {
    for op in 0..64 {
        if op == 17 {
            continue;
        }
        primary(op, full || matches!(op, 0 | 16 | 18), |word, s, t, low| {
            let bytes = word.to_be_bytes();
            if let Some(i) = expected(word, s, t, low) {
                check::<Wide>(PC, &bytes, i);
                // LDC1/SDC1 require even ft with FR=0. LWC1/SWC1
                // select individual 32-bit halves, including odd ft.
                if matches!(op, 53 | 61) && t % 2 == 1 {
                    assert!(Paired::decode_one(&bytes, &PC).is_err(), "{word:08x}");
                    assert!(Paired::form(&i).is_err(), "{i:?}");
                    assert!(Paired::encode_one(&i, &PC).is_err(), "{i:?}");
                } else {
                    check::<Paired>(PC, &bytes, i);
                }
            } else {
                assert!(Wide::decode_one(&bytes, &PC).is_err(), "FR=1 {word:08x}");
                assert!(Paired::decode_one(&bytes, &PC).is_err(), "FR=0 {word:08x}");
            }
        });
    }
}
