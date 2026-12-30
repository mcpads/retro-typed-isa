//! NEC V20/V30 instruction formats and V30MZ primary-opcode exclusions.
//! The expected bytes come from operand fields, independently of either decoder.
use typed_isa_core::{EncodeIntoError, InlineEncode, TypedIsa, UnplacedEncode};
use v30::{
    BitIndex, CodeLocation, EffectiveAddress, EffectiveAddressBase as Base,
    EffectiveAddressDisplacement as Disp, EncodeError, Instruction as I, Operand, OperandSize,
    SegmentRegister, V30,
};
use v30mz::{Instruction, V30Mz};

const LOCATION: CodeLocation = CodeLocation {
    seg: 0x1234,
    off: 0xfffe,
};

fn check<P: UnplacedEncode<CodeLocation = CodeLocation>>(op: &P::Instruction, expected: &[u8]) {
    assert_eq!(P::encode_one(op, &LOCATION).unwrap().as_slice(), expected);
    P::with_unplaced(op, |bytes| assert_eq!(bytes, expected)).unwrap();
    let mut out = [0xcc; 9];
    let used = P::encode_into(op, &LOCATION, &mut out).unwrap().get();
    assert_eq!(&out[..used], expected);
    assert!(out[used..].iter().all(|b| *b == 0xcc));
}

fn memory() -> Operand {
    Operand::Mem(
        EffectiveAddress::new(
            Some(SegmentRegister::ES),
            Base::BpDi,
            Disp::Signed(i16::MIN),
            OperandSize::Word,
        )
        .unwrap(),
    )
}

#[test]
fn lock_segment_displacement_and_immediate_survive_both_profiles() {
    let add = I::BusLock(Box::new(I::Add {
        dest: memory(),
        src: Operand::Imm16(0x1234),
    }));
    // LOCK ES ADD word [BP+DI-32768],1234h. mod=10, /0, r/m=011.
    let expected = [0xf0, 0x26, 0x81, 0x83, 0x00, 0x80, 0x34, 0x12];
    check::<V30>(&add, &expected);
    check::<V30Mz>(&Instruction::new(add).unwrap(), &expected);
}

#[test]
fn mz_checks_the_first_nonprefix_opcode_after_the_native_fields() {
    // NEC uPD70116 §3 SET1 word with immediate bit selector, /0.
    let set = |bit| I::Set1 {
        target: memory(),
        bit: BitIndex::Immediate(bit),
    };
    check::<V30>(&set(15), &[0x26, 0x0f, 0x1d, 0x83, 0, 0x80, 15]);
    assert_eq!(
        Instruction::new(set(15)),
        Err(v30mz::EncodeError::UndefinedPrimaryOpcode { opcode: 0x0f })
    );
    assert_eq!(
        Instruction::new(set(16)),
        Err(v30mz::EncodeError::BaseProfile(
            EncodeError::InvalidInstruction
        ))
    );
}

#[test]
fn prefix_validation_preserves_the_raw_byte_error() {
    let nested = |op| I::BusLock(Box::new(I::BusLock(Box::new(op))));
    for (op, error) in [
        (nested(I::Nop), EncodeError::InvalidInstruction),
        (
            nested(I::Unknown {
                raw: vec![0x90; 64],
            }),
            EncodeError::RawBytesNotExecutable,
        ),
    ] {
        assert_eq!(V30::encode_one(&op, &LOCATION), Err(error.clone()));
        assert_eq!(
            V30::with_encoded(&op, &LOCATION, |_| panic!("rejected bytes exposed")),
            Err(error.clone())
        );
        assert_eq!(
            V30::encode_unplaced_into(&op, &mut []),
            Err(EncodeIntoError::Encode(error.clone()))
        );
        assert_eq!(
            Instruction::new(op),
            Err(v30mz::EncodeError::BaseProfile(error))
        );
    }
}
