//! A downstream profile with only the original owned byte API. The wire
//! format puts the low PC byte before the operand. Deliberately inconsistent
//! encodings below exercise the installation boundary, including equal
//! lengths with the wrong source and aliases with the right source.
use program_analysis::{
    AnalysisError, RegisterProfile,
    memory::{Image, ImageError, ImagePart, MemoryProfile, OutputError},
};
use std::io::Error;
use typed_isa_core::{
    DecodedInstruction, InstructionBytes, ProfileSemanticsResult, StaticSemantics, StorageRelation,
    TypedIsa,
};

struct Wire;

impl TypedIsa for Wire {
    const PROFILE_ID: &'static str = "test-pc-byte";
    type Instruction = u8;
    type Form = ();
    type CodeLocation = u32;
    type DecodeError = Error;
    type EncodeError = Error;

    fn form(_: &u8) -> Result<(), Error> {
        Ok(())
    }

    fn encode_one(op: &u8, pc: &u32) -> Result<InstructionBytes, Error> {
        if pc % 2 == 1 {
            return Err(Error::other("odd address"));
        }
        Ok(InstructionBytes::new([*pc as u8, *op]).unwrap())
    }

    fn decode_one(src: &[u8], pc: &u32) -> Result<DecodedInstruction<u8>, Error> {
        let &[tag, op, ..] = src else {
            return Err(Error::other("truncated"));
        };
        if tag != *pc as u8 {
            return Err(Error::other("wrong PC"));
        }
        let (op, consumed) = match op {
            0xf0 => return Err(Error::other("reserved")),
            0xf1 => (op, &src[..1]),
            0xf2 => (0x42, &src[..2]),
            0xf3 => (op, &[tag, 0x00][..]),
            _ => (op, &src[..2]),
        };
        Ok(DecodedInstruction::new(
            op,
            InstructionBytes::new(consumed).unwrap(),
        ))
    }
}

impl StaticSemantics for Wire {
    type AnalysisPoint = u32;
    type IndirectTarget = ();
    type Boundary = ();
    type Location = ();
    type Reference = ();
    type SemanticError = Error;

    fn semantics(_: &u8, _: &u32) -> ProfileSemanticsResult<Self> {
        panic!("preparing or comparing bytes must not need a reachable graph")
    }

    fn storage_relation(_: &(), _: &()) -> StorageRelation {
        StorageRelation::Same
    }
}

impl RegisterProfile for Wire {
    fn tracks(_: &()) -> bool {
        false
    }
    fn constant(_: &u8, _: &u32, _: &(), _: impl Fn(&()) -> Option<u32>) -> Option<u32> {
        None
    }
}
impl MemoryProfile for Wire {}

#[test]
fn placed_bytes_are_checked_even_without_inline_encoding() {
    let code = [(0x104, 0x42), (0x100, 0x31)];
    let image = Image::<Wire>::new(&code).prepare().unwrap();
    let file = [0, 0x31, 0xee, 0xef, 4, 0x42];
    assert_eq!(
        image.check_output(&file, |a| Some((a - 0x100) as usize)),
        Ok(())
    );
    assert!(matches!(
        Image::<Wire>::new(&[(0x100, 2), (0x105, 3)]).prepare(),
        Err(ImageError::Analysis(AnalysisError::Encoding(1)))
    ));
    let conflict = Image::<Wire>::new(&code)
        .with_literals(&[(0x104, [0; 4])])
        .prepare();
    assert!(matches!(
        conflict,
        Err(ImageError::Analysis(AnalysisError::Literal(0x104)))
    ));
}

#[test]
fn each_instruction_must_match_in_identity_source_and_extent_after_its_bytes() {
    for op in 0xf0..=0xf3 {
        let code = [(0x20, 1), (0x22, op), (0x24, 3)];
        let image = Image::<Wire>::new(&code).prepare().unwrap();
        let mut file = [0x20, 1, 0x22, op, 0x24, 0xff];
        let offset = |a| Some((a - 0x20u32) as usize);
        assert_eq!(
            image.check_output(&file, offset),
            Err(OutputError::Decode(1))
        );
        file[3] = 0;
        assert_eq!(
            image.check_output(&file, offset),
            Err(OutputError::Mismatch {
                part: ImagePart::Instruction(1),
                address: 0x23,
                offset: 3,
                expected: op,
                actual: 0,
            })
        );
    }
}

#[test]
fn linear_output_uses_the_supplied_origin_and_preserves_inventory_order() {
    use ImagePart::{Instruction, Literal};
    use OutputError::{Decode, Empty, Mismatch, Outside, Unmapped};
    // The inventory starts at the higher PC. The literal occupies the
    // final four logical bytes, and the unclaimed gap may contain anything.
    let start = 0xffff_fff4;
    let code = [(start + 4, 0x73), (start, 0x29)];
    let words = [(0xffff_fffc, [0x35, 0, 0xac, 0xff])];
    let image = Image::<Wire>::new(&code)
        .with_literals(&words)
        .prepare()
        .unwrap();
    let mut file = [0xf4, 0x29, 3, 5, 0xf8, 0x73, 0xb7, 0, 0x35, 0, 0xac, 0xff];
    assert_eq!(image.check_linear_output(&file, start), Ok(()));
    assert_eq!(
        image.check_linear_output(&file[..11], start),
        Err(Outside {
            part: Literal(0xffff_fffc),
            address: u32::MAX,
            offset: 11,
        })
    );
    assert_eq!(
        image.check_linear_output(&file[4..], start + 4),
        Err(Unmapped {
            part: Instruction(1),
            address: start,
        })
    );
    file[0] ^= 1;
    file[5] ^= 1;
    assert_eq!(
        image.check_linear_output(&file, start),
        Err(Mismatch {
            part: Instruction(0),
            address: start + 5,
            offset: 5,
            expected: 0x73,
            actual: 0x72,
        })
    );
    let empty = Image::<Wire>::new(&[])
        .with_literals(&words)
        .prepare()
        .unwrap();
    assert_eq!(empty.check_linear_output(&file, start), Err(Empty));
    for op in 0xf0..=0xf3 {
        let code = [(0, op)];
        let image = Image::<Wire>::new(&code).prepare().unwrap();
        assert_eq!(image.check_linear_output(&[0, op], 0), Err(Decode(0)));
        assert_eq!(
            image.check_linear_output(&[0, op], u32::MAX),
            Err(Unmapped {
                part: Instruction(0),
                address: 0,
            })
        );
    }
}

#[test]
fn owned_decoder_fallback_keeps_the_reported_source_for_the_verifier() {
    // A faulty external decoder must not be repaired by slicing its input.
    let pc = 0x20;
    let source = [0x20, 0xf3, 0x99];
    let result = Wire::with_decoded(&source, &pc, |op, reported| {
        assert_eq!(op, 0xf3);
        assert_eq!(reported, [0x20, 0x00]);
        42
    });
    assert_eq!(result.unwrap(), 42);
    assert!(Wire::with_decoded(&source[..1], &pc, |_, _| panic!("truncated")).is_err());
    assert!(DecodedInstruction::from_slice(0, &[]).is_none());
    let decoded = DecodedInstruction::from_slice(42, &source).unwrap();
    assert_eq!(decoded.source().as_slice(), source);
}
