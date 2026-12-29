//! NEC V Series U11301E, MOV, PUSH, POP and Appendix B. The input bytes
//! select the two directions, displacement, override and register fields.
//! Lean supplies the bus bytes independently for each processor.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Image, ImageError, ImagePart, MemoryProfile, Policy, Reason, Violation},
};
use typed_isa_core::{AccessKind, AccessOccurrence};
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{self, Register16 as Word, SegmentRegister as Segment},
    Register16 as R,
    SegmentRegister::{DS, ES, SS},
    V30,
};
use v30mz::V30Mz;

const PC: CodeLocation = CodeLocation {
    seg: 0x3000,
    off: 0x100,
};
const ENTRY: AnalysisPoint = AnalysisPoint::new(PC, InterruptState::Enabled);
const BUS_SIZE: u32 = 1 << 20;

fn bus() -> ByteSpan {
    ByteSpan::new(0, BUS_SIZE).unwrap()
}

fn program<S: MemoryProfile<CodeLocation = CodeLocation>>(
    raw: &[u8],
) -> [(CodeLocation, S::Instruction); 1] {
    let decoded = S::decode_one(raw, &PC).unwrap();
    assert_eq!(decoded.source().as_slice(), raw);
    assert_eq!(
        S::encode_one(decoded.instruction(), &PC)
            .unwrap()
            .as_slice(),
        raw
    );
    [(PC, decoded.into_instruction())]
}

// Keep both discontinuities (a segment offset wrap and a physical bus
// wrap) in access order. No production addressing or span helper chooses
// which of the two bytes is protected.
fn portions(bytes: &[u32]) -> Vec<(u32, u32)> {
    match bytes {
        [a, b] if *b == a + 1 => vec![(*a, *b)],
        [] | [_] | [_, _] => bytes.iter().map(|&b| (b, b)).collect(),
        _ => panic!("expected a byte or a word"),
    }
}

fn scalar<S>(raw: &[u8], width: u8, bindings: &[(Location, Option<u32>)], expected: &[u32])
where
    S: MemoryProfile<
            CodeLocation = CodeLocation,
            AnalysisPoint = AnalysisPoint,
            Location = Location,
        >,
{
    let [write, known, missing, count, rest @ ..] = expected else {
        panic!("short scalar row")
    };
    let (bytes, permits) = rest.split_at(*count as usize);
    assert_eq!(*known, u32::from(!bytes.is_empty()));
    let unresolved = match (*known, *missing) {
        (0, 1) => Some(Error::Unresolved),
        (0, 0) => Some(Error::Unsupported),
        (1, 0) => None,
        _ => panic!("invalid reference status"),
    };
    let kind = [AccessKind::Read, AccessKind::Write][*write as usize];
    let locations: Vec<_> = bindings.iter().map(|(l, _)| l.clone()).collect();
    let inputs: Vec<_> = bindings
        .iter()
        .filter_map(|(l, n)| Some((l.clone(), (*n)?)))
        .collect();
    let analysis =
        RegisterAnalysis::<S>::analyze_with_inputs(&program::<S>(raw), ENTRY, &locations, &inputs)
            .unwrap();
    let ops = analysis.memory_operands(0).unwrap();
    let cases = analysis.memory_cases(0).unwrap();
    assert_eq!(cases.alternatives(), std::slice::from_ref(&ops));
    let first = ops.first().expect("a scalar access");
    assert_eq!(first.source.occurrence, AccessOccurrence::Always);
    assert_eq!(first.source.kind, kind);
    let Location::Memory(source) = &first.source.location else {
        panic!("not a memory operand")
    };
    assert_eq!(source.byte_len, width);
    // All encodings here use the accumulator. The memory write sources
    // it, and the memory read replaces it.
    let accumulator = if width == 1 {
        Location::Register8(v30::Register8::AL)
    } else {
        Word(R::AX)
    };
    let accesses = &analysis.graph().facts().instructions()[0]
        .semantics
        .location_accesses;
    assert!(accesses.iter().any(|a| a.location == accumulator
        && a.kind != kind
        && a.occurrence == AccessOccurrence::Always));
    let spans = portions(bytes);
    if let Some(error) = unresolved {
        assert_eq!(ops.len(), 1);
        assert_eq!(
            first.bytes,
            Err(error),
            "{} {raw:x?} {inputs:x?}",
            S::PROFILE_ID
        );
    } else {
        assert_eq!(bytes.len(), usize::from(width));
        assert_eq!(spans.len(), ops.len());
        for (part, &expected) in ops.iter().zip(&spans) {
            assert!(std::ptr::eq(part.source, first.source));
            assert_eq!(
                part.bytes.map(|b| (b.first(), b.last())),
                Ok(expected),
                "{} {raw:x?} {inputs:x?}",
                S::PROFILE_ID
            );
        }
    }
    permissions(&analysis, kind, &spans, unresolved, permits);
}

fn permissions<S>(
    analysis: &RegisterAnalysis<S>,
    kind: AccessKind,
    spans: &[(u32, u32)],
    unresolved: Option<Error>,
    permits: &[u32],
) where
    S: MemoryProfile<CodeLocation = CodeLocation, AnalysisPoint = AnalysisPoint>,
{
    // The fourth probe grants the entire bus except the final reference
    // byte. The fifth protects address zero independently of the operand.
    let last = spans.last().map_or(0, |&(_, end)| end);
    let hole: Vec<_> = [
        ByteSpan::new(0, last),
        ByteSpan::new(last + 1, BUS_SIZE - last - 1),
    ]
    .into_iter()
    .flatten()
    .collect();
    let all = Policy {
        readable: &[bus()],
        writable: &[bus()],
        protected: &[],
    };
    let policies = [
        all,
        Policy {
            writable: &[],
            ..all
        },
        Policy {
            readable: &[],
            ..all
        },
        Policy {
            readable: &hole,
            writable: &hole,
            ..all
        },
        Policy {
            protected: &[ByteSpan::new(0, 1).unwrap()],
            ..all
        },
    ];
    assert_eq!(permits.len(), policies.len());
    let outside = |i: usize| {
        let (first, last) = spans[i];
        (
            i,
            Reason::Outside {
                bytes: ByteSpan::new(first, last - first + 1).unwrap(),
            },
        )
    };
    for (probe, (p, &ok)) in policies.iter().zip(permits).enumerate() {
        let required = if ok == 1 {
            Ok(())
        } else {
            assert_eq!(ok, 0);
            let (operand, reason) = match (unresolved, probe) {
                (Some(e), _) => (0, Reason::Address(e)),
                (None, 1 | 2) => outside(0),
                (None, 3) => outside(spans.len() - 1),
                (None, 4) => (
                    spans.iter().position(|&(first, _)| first == 0).unwrap(),
                    Reason::Protected {
                        region: 0,
                        address: 0,
                    },
                ),
                _ => panic!("unexplained denial"),
            };
            Err(Violation::Operand {
                input: 0,
                operand,
                kind,
                reason,
            })
        };
        assert_eq!(
            analysis.verify_memory(p),
            required,
            "{} {spans:x?} {kind:?} probe {probe}",
            S::PROFILE_ID
        );
    }
}

fn image<S>(seg: u32, off: u16, expected: &[u32])
where
    S: MemoryProfile<
            CodeLocation = CodeLocation,
            AnalysisPoint = AnalysisPoint,
            Location = Location,
        >,
{
    // A3 lo hi is a three-byte MOV [disp16],AX. The alias may affect
    // just its first or last byte through a different DS.
    let [lo, hi] = off.to_le_bytes();
    let code = program::<S>(&[0xa3, lo, hi]);
    let policy = Policy {
        writable: &[bus()],
        ..Policy::default()
    };
    let args = [(Segment(DS), seg)];
    let tracked = [Segment(DS)];
    let analysis =
        RegisterAnalysis::<S>::analyze_with_inputs(&code, ENTRY, &tracked, &args).unwrap();
    analysis.verify_memory(&policy).unwrap();
    let ops = analysis.memory_operands(0).unwrap();
    let [op] = ops.as_slice() else {
        panic!("expected one store")
    };
    assert_eq!(op.source.kind, AccessKind::Write);
    let bytes = op.bytes.unwrap();
    let [first, last, ok] = expected else {
        panic!("invalid image row")
    };
    assert_eq!([bytes.first(), bytes.last()], [*first, *last]);
    let prepared = Image::<S>::new(&code).prepare().unwrap();
    match prepared.verify(ENTRY, &tracked, &args, &policy) {
        Ok(_) => assert_eq!(*ok, 1),
        Err(ImageError::Write {
            input: 0,
            operand: 0,
            part: ImagePart::Instruction(0),
            address,
        }) => {
            assert_eq!(*ok, 0);
            assert_eq!(
                address,
                (*first..=*last)
                    .find(|b| (0x30100..=0x30102).contains(b))
                    .unwrap()
            );
        }
        Err(e) => panic!("unexpected image error {e}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    // Mod 01 with reg 000 and the signed byte FE. No prefix and each
    // override are distinct inputs, even when selection agrees.
    for rm in 0..8u8 {
        for prefix in [0, 0x26u8, 0x2e, 0x36, 0x3e] {
            for (op, width) in [(0x8au8, 1), (0x89, 2), (0x8b, 2)] {
                let raw = [prefix, op, 0x40 | rm, 0xfe];
                let raw = &raw[usize::from(prefix == 0)..];
                for seed in 0..4 {
                    let bindings = [
                        (Segment(DS), (seed != 1).then_some(0xffff)),
                        (Segment(SS), Some(0x1234)),
                        (Segment(ES), Some(0x4500)),
                        (Word(R::BX), Some(0xfffe)),
                        (Word(R::BP), (seed != 2).then_some(1)),
                        (Word(R::SI), Some(3)),
                        (Word(R::DI), (seed != 3).then_some(0x13)),
                    ];
                    let mut expected = |cpu| {
                        rows.expected(
                            "segmented-ea",
                            &[rm.into(), prefix.into(), op.into(), seed, cpu],
                        )
                    };
                    scalar::<V30>(raw, width, &bindings, &expected(0));
                    scalar::<V30Mz>(raw, width, &bindings, &expected(1));
                }
            }
        }
    }
    for op in [0x50u8, 0x58] {
        for sp in [0, 1, 2, 17, 15, 0xffff, 0x10000] {
            let bindings = [
                (Segment(SS), Some(0xffff)),
                (Word(R::SP), (sp < 0x10000).then_some(sp)),
            ];
            let mut expected = |cpu| rows.expected("segmented-stack", &[op.into(), sp, cpu]);
            scalar::<V30>(&[op], 2, &bindings, &expected(0));
            scalar::<V30Mz>(&[op], 2, &bindings, &expected(1));
        }
    }
    for seg in [0x3000, 0x2fff, 0x3001, 0x2ff0] {
        for off in [
            0xefu16, 0xf0, 0xff, 0x100, 0x102, 0x103, 0x10f, 0x110, 0x200,
        ] {
            let mut expected = |cpu| rows.expected("segmented-image", &[seg, off.into(), cpu]);
            image::<V30>(seg, off, &expected(0));
            image::<V30Mz>(seg, off, &expected(1));
        }
    }
}
