//! MIPS32 Vol. II load/store and little-endian merge diagrams.
//! PSPDEV VFPU documentation, LV.S, LV.Q, SV.S, SV.Q, SVL.Q and SVR.Q.
//! Expected offsets are extent formulas over bytes or whole elements.
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Instruction, Location::GeneralRegister as G,
    VfpuPrefixState, decode_word,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Image, ImageError, ImagePart, Policy, Reason, Violation},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
};

const AT: AnalysisPoint = AnalysisPoint::new(0x1000, VfpuPrefixState::inactive());
fn code(words: &[u32]) -> Vec<(u32, Instruction)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &word)| {
            let pc = AT.location + (i as u32) * 4;
            (pc, decode_word(word, pc).unwrap())
        })
        .collect()
}

fn span(base: u32, bytes: u32) -> ByteSpan {
    ByteSpan::new(base, bytes).unwrap()
}

fn analyze(word: u32, base: Option<u32>) -> RegisterAnalysis<Allegrex> {
    let input = base.map(|n| (G(R::A0), n));
    RegisterAnalysis::analyze_with_inputs(&code(&[word]), AT, &[G(R::A0)], input.as_slice())
        .unwrap()
}

#[test]
fn integer_fpu_and_vfpu_transfers_check_natural_alignment_and_occurrence() {
    for (encoding, kind, width) in [
        (0x8000_0000, Read, 1),
        (0x9000_0000, Read, 1),
        (0xa000_0000, Write, 1),
        (0x8400_0000, Read, 2),
        (0x9400_0000, Read, 2),
        (0xa400_0000, Write, 2),
        (0x8c00_0000, Read, 4),
        (0xac00_0000, Write, 4),
        (0xc000_0000, Read, 4),
        (0xe000_0000, Write, 4), // LL / SC
        (0xc400_0000, Read, 4),
        (0xe400_0000, Write, 4),
        (0xc800_0000, Read, 4),
        (0xe800_0000, Write, 4),
        (0xd800_0000, Read, 16),
        (0xf800_0000, Write, 16),
        (0xf800_0002, Write, 16),
    ] {
        // Negative displacement. On SV.Q,WB bit 1 is a selector.
        let word = encoding | 0x0081_fff0;
        let occurrence = if encoding == 0xe000_0000 {
            Conditional
        } else {
            Always
        };
        assert_eq!(
            analyze(word, None).memory_operands(0).unwrap()[0].bytes,
            Err(Error::Unresolved)
        );
        for low in 0..16 {
            let addr = 0x2000 + low;
            let a = analyze(word, Some(addr + 16));
            let ops = a.memory_operands(0).unwrap();
            assert_eq!(ops.len(), 1);
            let op = &ops[0];
            assert_eq!((op.source.kind, op.source.occurrence), (kind, occurrence));
            let expected = if addr % width == 0 {
                Ok(span(addr, width))
            } else {
                Err(Error::Misaligned {
                    address: addr,
                    alignment: width,
                })
            };
            assert_eq!(op.bytes, expected, "{word:08x} at {addr:08x}");
        }
    }
}

#[test]
fn merges_select_only_the_touched_bytes_even_when_the_low_address_bits_are_set() {
    for (encoding, kind, left, width, element) in [
        (0x8800_0000, Read, true, 4, 1),
        (0x9800_0000, Read, false, 4, 1),
        (0xa800_0000, Write, true, 4, 1),
        (0xb800_0000, Write, false, 4, 1),
        (0xf400_0000, Write, true, 16, 4),
        (0xf400_0002, Write, false, 16, 4),
    ] {
        for low in 0..16 {
            let a = analyze(encoding | 0x0081_0000, Some(0xffff_fff0 + low));
            let start = 0xffff_fff0 + low / width * width;
            let lane = low % width / element * element;
            let selected = if left {
                span(start, lane + element)
            } else {
                span(start + lane, width - lane)
            };
            let ops = a.memory_operands(0).unwrap();
            assert_eq!(ops.len(), 1);
            assert_eq!(ops[0].source.kind, kind);
            assert_eq!(ops[0].bytes, Ok(selected));
            a.verify_memory(&Policy {
                readable: &[selected],
                writable: &[selected],
                protected: &[],
            })
            .unwrap();
        }
    }
    // $zero is known without a supplied value. The CPU adds modulo 2^32.
    let a = analyze(0xb801_ffff, None);
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Ok(span(u32::MAX, 1))
    );
    assert!(a.memory_operands(1).is_none());
}

#[test]
fn conditional_stores_and_taken_only_slots_are_possible_writes() {
    // SC a0,0(a0) uses the base before the success indicator replaces it.
    let sc = analyze(0xe084_0000, Some(0x2000));
    let p = Policy {
        writable: &[span(0x1000, 0x2000)],
        protected: &[span(0x2003, 1)],
        ..Policy::default()
    };
    assert!(matches!(
        sc.verify_memory(&p),
        Err(Violation::Operand {
            reason: Reason::Protected {
                address: 0x2003,
                ..
            },
            ..
        })
    ));
    assert_eq!(sc.after(0, &G(R::A0)).unwrap().constant, None);
    // BEQL a1,zero,+1 / SWR at,3(a0). The slot can touch just the
    // fourth byte of the branch, including when both paths reach PC+8.
    let verify = |word| {
        let seq = code(&[word, 0xb881_0003, 0]);
        Image::<Allegrex>::new(&seq).verify(AT, &[G(R::A0)], &[(G(R::A0), 0x1000)], &p)
    };
    assert!(matches!(
        verify(0x50a0_0001),
        Err(ImageError::Write {
            input: 1,
            part: ImagePart::Instruction(0),
            address: 0x1003,
            ..
        })
    ));
    verify(0x5400_0001).unwrap(); // BNEL zero,zero cannot execute the store.
}

#[test]
fn a_cache_writeback_cannot_be_authorized_as_an_ordinary_store() {
    // CACHE hit writeback D, 0(a0). Its effect has no data-byte extent.
    let a = analyze(0xbc9a_0000, Some(0x2000));
    assert!(matches!(
        a.verify_memory(&Policy {
            writable: &[span(0x2000, 4096)],
            ..Policy::default()
        }),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Unsupported),
            ..
        })
    ));
}
