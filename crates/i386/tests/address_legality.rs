//! Intel 80386 PRM, §§17.1–17.2, Tables 17-2 through 17-4. Public enum
//! literals can bypass the address constructors. A typed instruction still
//! has to have a legal encoding with the requested operands.
use i386::{
    Address16Base as A, BinaryOperation, CodeLocation,
    CodeMode::{self, Code16, Code32},
    Displacement as D, EffectiveAddress as Ea, GeneralRegister, I386Code32, Instruction,
    MemoryOperand, MemoryWidth, Operand, Operation, Prefix, PrefixSequence, Register8,
    Register32::*,
    Scale, ScaledIndex, decode_bytes, encode_bytes,
};
use typed_isa_core::{EncodeIntoError, InlineEncode, TypedIsa, UnplacedEncode};

fn add(
    mode: CodeMode,
    address: Ea,
    overrides: usize,
) -> Result<Instruction, i386::InstructionConstructionError> {
    Instruction::new(
        mode,
        PrefixSequence::new(vec![Prefix::OperandSizeOverride; overrides]).unwrap(),
        Operation::Binary(BinaryOperation::Add),
        vec![
            Operand::Memory(MemoryOperand::new(MemoryWidth::Byte, None, address)),
            Operand::GeneralRegister(GeneralRegister::Byte(Register8::Cl)),
        ],
    )
}

#[test]
fn reserved_modrm_fields_cannot_be_selected_via_public_literals() {
    let mut mismatches = Vec::new();
    for displacement in [
        D::None,
        D::Byte(0),
        D::Word(0),
        D::Doubleword(0),
        D::AbsoluteWord(0),
        D::AbsoluteDoubleword(0),
    ] {
        for base in [
            A::BxSi,
            A::BxDi,
            A::BpSi,
            A::BpDi,
            A::Si,
            A::Di,
            A::Bp,
            A::Bx,
            A::Direct,
        ] {
            // mod=00 r/m=110 is disp16. [BP] needs a displacement.
            let valid = match base {
                A::Direct => matches!(displacement, D::AbsoluteWord(_)),
                A::Bp => matches!(displacement, D::Byte(_) | D::Word(_)),
                _ => matches!(displacement, D::None | D::Byte(_) | D::Word(_)),
            };
            let literal = Ea::Bits16 { base, displacement };
            assert_eq!(
                Ea::bits16(base, displacement).ok(),
                valid.then_some(literal)
            );
            if add(Code16, literal, 0).is_ok() != valid {
                mismatches.push(literal);
            }
        }
        for base in [
            None,
            Some(Eax),
            Some(Ecx),
            Some(Edx),
            Some(Ebx),
            Some(Esp),
            Some(Ebp),
            Some(Esi),
            Some(Edi),
        ] {
            for uses_sib in [false, true] {
                for index in [None, Some(ScaledIndex::new(Edi, Scale::Eight).unwrap())] {
                    // r/m=100 requires a SIB, and mod=00 base=101
                    // means disp32 with no base (also with an index).
                    let valid = (uses_sib || (base != Some(Esp) && index.is_none()))
                        && match base {
                            None => matches!(displacement, D::AbsoluteDoubleword(_)),
                            Some(Ebp) => matches!(displacement, D::Byte(_) | D::Doubleword(_)),
                            _ => matches!(displacement, D::None | D::Byte(_) | D::Doubleword(_)),
                        };
                    let literal = Ea::Bits32 {
                        base,
                        index,
                        displacement,
                        uses_sib,
                    };
                    assert_eq!(
                        Ea::bits32(base, index, displacement, uses_sib).ok(),
                        valid.then_some(literal)
                    );
                    if add(Code32, literal, 0).is_ok() != valid {
                        mismatches.push(literal);
                    }
                }
            }
        }
    }
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

#[test]
fn instruction_limit_includes_sib_and_displacement() {
    let ea = Ea::bits32(Some(Esp), None, D::Doubleword(-1), true).unwrap();
    for n in 0..=14 {
        let mut bytes = vec![0x66; n];
        bytes.extend([0x00, 0x8c, 0x24, 0xff, 0xff, 0xff, 0xff]);
        let constructed = add(Code32, ea, n);
        let decoded = decode_bytes(&bytes, Code32);
        if bytes.len() <= 15 {
            let instruction = constructed.unwrap();
            assert_eq!(encode_bytes(&instruction).unwrap(), bytes);
            let last = CodeLocation::new(0x1234, u32::MAX - (bytes.len() as u32 - 1));
            I386Code32::with_encoded(&instruction, &last, |raw| assert_eq!(raw, bytes)).unwrap();
            assert_eq!(decoded.unwrap().instruction(), &instruction);
        } else {
            assert!(decoded.is_err());
            assert!(constructed.is_err(), "{bytes:02x?}");
        }
    }
}

// Ch. 17 immediate fields, TEST p.405 and ADD encodings. F6 /0 ib
// is an ordinary byte. Only 83 /0 ib here extends it to a wider value.
#[test]
fn immediate_width_is_not_its_semantic_type() {
    use i386::{Immediate::*, Register16};
    for (mode, wide) in [
        (Code16, GeneralRegister::Word(Register16::Ax)),
        (Code32, GeneralRegister::Doubleword(Eax)),
    ] {
        for r in [GeneralRegister::Byte(Register8::Al), wide] {
            for imm in [
                Byte(0x80),
                SignExtendedByte(-128),
                Word(0xff80),
                Doubleword(0xffff_ff80),
            ] {
                for op in [BinaryOperation::Add, BinaryOperation::Test] {
                    let valid = match imm {
                        Byte(_) => r != wide,
                        SignExtendedByte(_) => op == BinaryOperation::Add && r == wide,
                        Word(_) => r == wide && mode == Code16,
                        Doubleword(_) => r == wide && mode == Code32,
                    };
                    let operands = vec![Operand::GeneralRegister(r), Operand::Immediate(imm)];
                    let result = Instruction::new(
                        mode,
                        PrefixSequence::default(),
                        Operation::Binary(op),
                        operands.clone(),
                    );
                    assert_eq!(result.is_ok(), valid, "{mode:?} {op:?} {operands:?}");
                    if let Ok(i) = result {
                        let bytes = encode_bytes(&i).unwrap();
                        let decoded = decode_bytes(&bytes, mode).unwrap();
                        assert_eq!(decoded.instruction().operands(), operands);
                    }
                }
            }
        }
    }
}

// Intel 80386 PRM ch. 17, LOCK and ADD 81 /0 id. In a 16-bit code
// segment both size overrides, FS and LOCK take four of the 15 bytes.
#[test]
fn inline_encoding_preserves_all_fifteen_bytes_and_the_d_bit() {
    use i386::{EncodeError, I386Code16, Immediate, SegmentRegister::Fs};
    let address = Ea::bits32(
        Some(Ebp),
        Some(ScaledIndex::new(Esi, Scale::Four).unwrap()),
        D::Doubleword(0x1234_5678),
        true,
    )
    .unwrap();
    let add = Instruction::new(
        Code16,
        PrefixSequence::new(vec![
            Prefix::Lock,
            Prefix::Segment(Fs),
            Prefix::AddressSizeOverride,
            Prefix::OperandSizeOverride,
        ])
        .unwrap(),
        Operation::Binary(BinaryOperation::Add),
        vec![
            Operand::Memory(MemoryOperand::new(
                MemoryWidth::Doubleword,
                Some(Fs),
                address,
            )),
            Operand::Immediate(Immediate::Doubleword(0x90ab_cdef)),
        ],
    )
    .unwrap();
    let expected = [
        0xf0, 0x64, 0x67, 0x66, 0x81, 0x84, 0xb5, 0x78, 0x56, 0x34, 0x12, 0xef, 0xcd, 0xab, 0x90,
    ];
    let last = CodeLocation::new(0x1234, 0xfff1);
    let past = CodeLocation::new(0x1234, 0xfff2);
    let overflow = EncodeError::LocationOverflow {
        location: past,
        mode: Code16,
    };
    let wrong_mode = EncodeError::CodeModeMismatch {
        expected: Code32,
        actual: Code16,
    };
    assert_eq!(encode_bytes(&add).unwrap(), expected);
    assert_eq!(
        I386Code16::encode_one(&add, &last).unwrap().as_slice(),
        expected
    );
    assert_eq!(I386Code16::encode_one(&add, &past), Err(overflow.clone()));
    assert_eq!(
        I386Code32::encode_one(&add, &CodeLocation::new(0, u32::MAX)),
        Err(wrong_mode.clone())
    );

    let mut output = [0xaa; 16];
    assert_eq!(
        I386Code16::encode_into(&add, &last, &mut output)
            .unwrap()
            .get(),
        15
    );
    assert_eq!(&output[..15], expected);
    assert_eq!(output[15], 0xaa);
    I386Code16::with_unplaced(&add, |bytes| assert_eq!(bytes, expected)).unwrap();
    assert_eq!(
        I386Code16::with_encoded(&add, &past, |_| unreachable!()),
        Err(overflow)
    );
    assert_eq!(
        I386Code32::with_unplaced(&add, |_| unreachable!()),
        Err(wrong_mode.clone())
    );
    assert_eq!(
        I386Code32::encode_into(&add, &CodeLocation::new(0, u32::MAX), &mut []),
        Err(EncodeIntoError::Encode(wrong_mode))
    );
}
