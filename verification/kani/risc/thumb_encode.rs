//! Typed inputs from ARM DDI 0100I A7.1, independent of the decoder
//! and the numeric discriminants of the operation enums.
use arm7tdmi::{
    Arm7TdmiThumb as Thumb, EncodeError as Error, LowRegister, Register, ThumbAluOperation as Alu,
    ThumbImmediateOperation as Imm, ThumbInstruction as Op, ThumbInstructionForm as Form,
    encode_thumb_bytes,
};
use typed_isa_core::{InlineEncode, TypedIsa, UnplacedEncode};

fn unaligned(error: Error, pc: u32, required: u8) {
    assert!(matches!(
        error,
        Error::UnalignedAddress { location, alignment }
            if location == pc && alignment == required
    ));
}

// Apply the specification to each result separately. A shared encoder
// could give both interfaces the same incorrect bytes.
fn unplaced(i: &Op, check: impl Fn(Result<&[u8], Error>)) {
    match encode_thumb_bytes(i) {
        Ok(bytes) => check(Ok(&bytes)),
        Err(error) => check(Err(error)),
    }
    if let Err(error) = Thumb::with_unplaced(i, |bytes| check(Ok(bytes))) {
        check(Err(error));
    }
}

fn placed(i: &Op, pc: u32, check: impl Fn(Result<&[u8], Error>)) {
    match Thumb::encode_one(i, &pc) {
        Ok(bytes) => check(Ok(bytes.as_slice())),
        Err(error) => check(Err(error)),
    }
    if let Err(error) = Thumb::with_encoded(i, &pc, |bytes| check(Ok(bytes))) {
        check(Err(error));
    }
}

// A2.7 and A6.1. Sequential execution advances by two in Thumb state
// and must stay in the address space. BX has no sequential edge.
fn short(i: Op, form: Form, word: u16, pc: u32, alignment: u8, sequential: bool) {
    let bytes = word.to_le_bytes();
    assert_eq!(Thumb::form(&i).unwrap(), form);
    unplaced(&i, |result| assert_eq!(result.unwrap(), &bytes));
    placed(&i, pc, |result| {
        if pc % u32::from(alignment) != 0 {
            unaligned(result.unwrap_err(), pc, alignment);
        } else if sequential && u64::from(pc) + 2 >= 1 << 32 {
            assert!(matches!(result, Err(Error::InvalidOperand { .. })));
        } else {
            assert_eq!(result.unwrap(), &bytes);
        }
    });
}

// A7.1.42. MOV (1) puts the entire immediate in the first byte.
#[kani::proof]
#[kani::unwind(6)]
fn movs() {
    let d = kani::any::<u8>() % 8;
    let immediate: u8 = kani::any();
    let i = Op::Immediate {
        operation: Imm::Move,
        register: LowRegister::new(d).unwrap(),
        immediate,
    };
    let word = 0x2000 + 256 * u16::from(d) + u16::from(immediate);
    short(i, Form::Immediate(Imm::Move), word, kani::any(), 2, true);
}

// A7.1.10, .26, .48, .45 and DDI 0406C.d A8.8.115 T1.
#[kani::proof]
#[kani::unwind(6)]
fn alu() {
    let pc: u32 = kani::any();
    let d = kani::any::<u8>() % 8;
    let m = kani::any::<u8>() % 8;
    let (operation, base) = match kani::any::<u8>() % 4 {
        0 => (Alu::And, 0x4000),
        1 => (Alu::ExclusiveOr, 0x4040),
        2 => (Alu::Or, 0x4300),
        _ => (Alu::Multiply, 0x4340),
    };
    let i = Op::Alu {
        operation,
        destination: LowRegister::new(d).unwrap(),
        source: LowRegister::new(m).unwrap(),
    };
    // ThumbMultiply.restriction. A bad address takes precedence over
    // a pre-v6 MUL operand conflict only for the placed operation.
    if operation == Alu::Multiply && d == m {
        assert!(matches!(Thumb::form(&i), Err(Error::InvalidOperand { .. })));
        unplaced(&i, |result| {
            assert!(matches!(result, Err(Error::InvalidOperand { .. })))
        });
        placed(&i, pc, |result| {
            if pc % 2 != 0 {
                unaligned(result.unwrap_err(), pc, 2);
            } else {
                assert!(matches!(result, Err(Error::InvalidOperand { .. })));
            }
        });
    } else {
        let word = base + 8 * u16::from(m) + u16::from(d);
        short(i, Form::Alu(operation), word, pc, 2, true);
    }
}

// A7.1.19. Using PC as the operand requires a word boundary.
#[kani::proof]
#[kani::unwind(6)]
fn bx() {
    let m = kani::any::<u8>() % 16;
    let i = Op::BranchExchange {
        source: Register::new(m).unwrap(),
    };
    let alignment = if m == 15 { 4 } else { 2 };
    let word = 0x4700 + 8 * u16::from(m);
    short(i, Form::BranchExchange, word, kani::any(), alignment, false);
}

// A7.1.17 and ThumbLink.disjoint_offsets. Recover the displacement
// arithmetically from the observed halfwords, without shifting the input.
fn check_pair(bytes: &[u8], displacement: i32) {
    assert_eq!(bytes.len(), 4);
    let first = i64::from(u16::from_le_bytes([bytes[0], bytes[1]]));
    let second = i64::from(u16::from_le_bytes([bytes[2], bytes[3]]));
    assert!((0xf000..0xf800).contains(&first));
    assert!((0xf800..=0xffff).contains(&second));
    let high = if first < 0xf400 {
        first - 0xf000
    } else {
        first - 0xf800
    };
    assert_eq!(4096 * high + 2 * (second - 0xf800), i64::from(displacement));
}

fn bad_offset(error: Error, d: i32) {
    if d % 2 != 0 {
        assert!(matches!(error, Error::UnalignedField { value, alignment: 2, .. } if value == d));
    } else {
        assert!(matches!(
            error,
            Error::FieldOutOfRange { value, maximum: 4_194_302, .. } if value == d as u32
        ));
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn bl() {
    let d: i32 = kani::any();
    let pc: u32 = kani::any();
    let i = Op::BranchLink { displacement: d };
    let encodable = d % 2 == 0 && (-4_194_304..=4_194_302).contains(&d);
    if encodable {
        assert_eq!(Thumb::form(&i).unwrap(), Form::BranchLink);
    } else {
        bad_offset(Thumb::form(&i).unwrap_err(), d);
    }
    unplaced(&i, |result| {
        if encodable {
            check_pair(result.unwrap(), d);
        } else {
            bad_offset(result.unwrap_err(), d);
        }
    });
    let last = i64::from(pc) + 3;
    let target = i64::from(pc) + 4 + i64::from(d);
    placed(&i, pc, |result| {
        if pc % 2 != 0 {
            unaligned(result.unwrap_err(), pc, 2);
        } else if !encodable {
            bad_offset(result.unwrap_err(), d);
        } else if last > i64::from(u32::MAX) || !(0..=i64::from(u32::MAX)).contains(&target) {
            assert!(matches!(result, Err(Error::InvalidOperand { .. })));
        } else {
            check_pair(result.unwrap(), d);
        }
    });
}

// The buffer is a sub-slice surrounded by arbitrary bytes. Check the
// complete observation, including both guards and any unused suffix.
fn destination(i: &Op, pc: Option<u32>, width: usize, valid: bool, check: impl FnOnce(&[u8])) {
    use typed_isa_core::EncodeIntoError::{BufferTooSmall, Encode};

    let original = kani::any::<[u8; 7]>();
    let mut actual = original;
    let available = usize::from(kani::any::<u8>() % 6);
    let buffer = &mut actual[1..1 + available];
    let result = match pc {
        Some(pc) => Thumb::encode_into(i, &pc, buffer),
        None => Thumb::encode_unplaced_into(i, buffer),
    };
    if !valid {
        assert!(matches!(result, Err(Encode(_))));
        assert_eq!(actual, original);
    } else if available < width {
        assert_eq!(
            result,
            Err(BufferTooSmall {
                needed: width,
                available
            })
        );
        assert_eq!(actual, original);
    } else {
        assert_eq!(result.unwrap().get(), width);
        check(&actual[1..1 + width]);
        assert_eq!(actual[0], original[0]);
        for index in 1 + width..7 {
            assert_eq!(actual[index], original[index]);
        }
    }
}

#[kani::proof]
#[kani::unwind(9)]
fn bx_destination() {
    let m = kani::any::<u8>() % 16;
    let i = Op::BranchExchange {
        source: Register::new(m).unwrap(),
    };
    let pc = kani::any::<Option<u32>>();
    let valid = pc.is_none_or(|a| a % 2 == 0 && (m != 15 || a % 4 == 0));
    destination(&i, pc, 2, valid, |b| assert_eq!(b, &[8 * m, 0x47]));
}

#[kani::proof]
#[kani::unwind(9)]
fn bl_destination() {
    let d: i32 = kani::any();
    let pc = kani::any::<Option<u32>>();
    let i = Op::BranchLink { displacement: d };
    let valid = d % 2 == 0
        && (-4_194_304..=4_194_302).contains(&d)
        && pc.is_none_or(|a| {
            let base = i64::from(a) + 4;
            a % 2 == 0 && base <= 1 << 32 && (0..1 << 32).contains(&(base + i64::from(d)))
        });
    destination(&i, pc, 4, valid, |b| check_pair(b, d));
}
