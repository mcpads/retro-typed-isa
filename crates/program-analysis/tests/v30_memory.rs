//! NEC V20/V30 User's Manual §§10–11 and V Series U11301E, including
//! INS/EXT, PREPARE, POP R and the interrupt entry. All coordinates
//! below are bus bytes, with register names as exposed by v30.
#![cfg(feature = "v30")]
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Image, ImageAddress, ImageError, ImagePart, Policy, Reason, Violation},
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always, Conditional},
};
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{self as L, Register16 as Word, SegmentRegister as Segment},
    Register16 as W, SegmentRegister as S, V30, decode_bytes,
};

const PC: CodeLocation = CodeLocation {
    seg: 0x5678,
    off: 0,
};

fn at(pc: CodeLocation) -> AnalysisPoint {
    AnalysisPoint::new(pc, InterruptState::Enabled)
}

fn analysis(bytes: &[u8], inputs: &[(L, u32)]) -> RegisterAnalysis<V30> {
    let ins = decode_bytes(bytes).unwrap();
    assert_eq!(ins.byte_len, bytes.len());
    let regs: Vec<_> = inputs.iter().map(|(l, _)| l.clone()).collect();
    RegisterAnalysis::analyze_with_inputs(&[(PC, ins.instruction)], at(PC), &regs, inputs).unwrap()
}

fn span(base: u32, len: u32) -> ByteSpan {
    ByteSpan::new(base, len).unwrap()
}

fn operands(
    bytes: &[u8],
    inputs: &[(L, u32)],
) -> Vec<(AccessKind, AccessOccurrence, Result<ByteSpan, Error>)> {
    analysis(bytes, inputs)
        .memory_operands(0)
        .unwrap()
        .into_iter()
        .map(|op| (op.source.kind, op.source.occurrence, op.bytes))
        .collect()
}

#[test]
fn effective_offset_wraps_before_default_or_overridden_segment_is_added() {
    let values = [
        (Segment(S::DS), 0x1234),
        (Segment(S::SS), 0x2222),
        (Segment(S::ES), 0x3456),
        (Word(W::BX), 0xffff),
        (Word(W::BP), 0xffff),
        (Word(W::SI), 6),
    ];
    // [BX+SI-2] or [BP+SI-2]. Both give offset 3, including the odd low byte.
    for (bytes, first) in [
        (&[0x8b, 0x40, 0xfe][..], 0x12343),
        (&[0x8b, 0x42, 0xfe], 0x22223),
        (&[0x26, 0x8b, 0x42, 0xfe], 0x34563),
        (&[0x2e, 0x8b, 0x42, 0xfe], 0x56783),
    ] {
        assert_eq!(
            operands(bytes, &values),
            [(Read, Always, Ok(span(first, 2)))]
        );
        assert_eq!(
            operands(bytes, &values[..5]),
            [(Read, Always, Err(Error::Unresolved))]
        );
    }
    // LEA uses the same ModR/M expression without a bus access.
    assert!(operands(&[0x8d, 0x42, 0xfe], &[]).is_empty());
}

#[test]
fn xlat_and_string_sources_observe_only_the_selected_registers() {
    let inputs = [
        (Segment(S::DS), 0x1111),
        (Segment(S::ES), 0x2222),
        (Word(W::SI), 0x40),
        (Word(W::DI), 0x2a),
        (Word(W::AX), 0xaa11),
        (Word(W::BX), 0xfff0),
    ];
    // CS:[BX+AL] = 5678:0001. No AH contribution.
    assert_eq!(
        operands(&[0x2e, 0xd7], &inputs),
        [(Read, Always, Ok(span(0x56781, 1)))]
    );
    // CS: overrides only the source of MOVSW.
    assert_eq!(
        operands(&[0x2e, 0xa5], &inputs),
        [
            (Read, Always, Ok(span(0x567c0, 2))),
            (Write, Always, Ok(span(0x2224a, 2)))
        ]
    );
    // EXT with length 16 may read a second word depending on CL.
    assert_eq!(
        operands(&[0x0f, 0x3b, 0xc1, 0x0f], &inputs),
        [
            (Read, Always, Ok(span(0x11150, 2))),
            (Read, Conditional, Ok(span(0x11152, 2)))
        ]
    );
}

#[test]
fn stack_frames_use_the_incoming_bp_and_sp_and_preserve_the_popa_hole() {
    let inputs = [
        (Segment(S::SS), 0x7000),
        (Word(W::SP), 0x100),
        (Word(W::BP), 0x800),
    ];
    assert_eq!(
        operands(&[0x61], &inputs),
        [
            (Read, Always, Ok(span(0x70100, 6))),
            (Read, Always, Ok(span(0x70108, 8)))
        ]
    );
    // Level 3 saves BP, two enclosing pointers, and the new frame pointer.
    // Allocation of 16 local bytes does not initialize them.
    assert_eq!(
        operands(&[0xc8, 0x10, 0, 3], &inputs),
        [
            (Write, Always, Ok(span(0x700f8, 8))),
            (Read, Always, Ok(span(0x707fc, 4)))
        ]
    );
    assert_eq!(
        operands(&[0xc9], &inputs),
        [(Read, Always, Ok(span(0x70800, 2)))]
    );
    // INTO can push three words and reads vector 4 from the fixed segment.
    assert_eq!(
        operands(&[0xce], &inputs),
        [
            (Write, Conditional, Ok(span(0x700fa, 6))),
            (Read, Conditional, Ok(span(16, 4)))
        ]
    );
}

#[test]
fn full_word_and_pointer_permissions_include_the_last_byte() {
    let inputs = [(Segment(S::DS), 0x1000)];
    // LES AX,[1234h] and ADD [1234h],AX.
    assert_eq!(
        operands(&[0xc4, 0x06, 0x34, 0x12], &inputs),
        [(Read, Always, Ok(span(0x11234, 4)))]
    );
    let add = [0x01, 0x06, 0x34, 0x12];
    assert_eq!(
        operands(&add, &inputs),
        [
            (Read, Always, Ok(span(0x11234, 2))),
            (Write, Always, Ok(span(0x11234, 2)))
        ]
    );
    let both = Policy {
        readable: &[span(0x11234, 2)],
        writable: &[span(0x11234, 2)],
        protected: &[],
    };
    let a = analysis(&add, &inputs);
    a.verify_memory(&both).unwrap();
    assert!(matches!(
        a.verify_memory(&Policy {
            protected: &[span(0x11235, 1)],
            ..both
        }),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Protected {
                address: 0x11235,
                ..
            }
        })
    ));
    // A four-byte pointer spanning the segment end is outside the scalar rule.
    assert_eq!(
        operands(&[0xc4, 0x06, 0xfe, 0xff], &inputs),
        [(Read, Always, Err(Error::Unsupported))]
    );
}

#[test]
fn bus_wrap_preserves_both_parts_and_the_access_that_owns_them() {
    let a = analysis(&[0xa3, 15, 0], &[(Segment(S::DS), 0xffff)]);
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 2);
    assert!(std::ptr::eq(ops[0].source, ops[1].source));
    assert_eq!(ops[0].bytes, Ok(span(0xfffff, 1)));
    assert_eq!(ops[1].bytes, Ok(span(0, 1)));
    let last = span(0xfffff, 1);
    let both = Policy {
        writable: &[last, span(0, 1)],
        ..Default::default()
    };
    a.verify_memory(&both).unwrap();
    assert!(matches!(
        a.verify_memory(&Policy {
            writable: &[last],
            ..both
        }),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            ..
        })
    ));
}

#[test]
fn a_repeated_operand_or_an_external_bus_cycle_cannot_pass_as_a_scalar() {
    let all = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    };
    let inputs = [
        (Segment(S::DS), 0x1111),
        (Segment(S::ES), 0x2222),
        (Word(W::SI), 0),
        (Word(W::DI), 0),
        (Word(W::CX), 4),
    ];
    for (bytes, count) in [
        (&[0x2e, 0xf3, 0xa4][..], 2),
        (&[0x0f, 0x20], 3),
        (&[0x0f, 0x22], 3),
        (&[0x0f, 0x26], 2),
        (&[0xe4, 0x30], 1),
        (&[0xd8, 0x06, 0x34, 0x12], 1),
    ] {
        let a = analysis(bytes, &inputs);
        let ops = a.memory_operands(0).unwrap();
        assert_eq!(ops.len(), count);
        assert!(ops.iter().all(|op| op.bytes == Err(Error::Unsupported)));
        assert!(a.verify_memory(&all).is_err());
    }
}

#[test]
fn bus_aliases_of_code_are_protected_even_through_another_segment() {
    let pc = CodeLocation {
        seg: 0xffff,
        off: 0x10,
    };
    let store = decode_bytes(&[0xa2, 0, 0]).unwrap().instruction; // DS:0000
    let code = [(pc, store)];
    let image = Image::<V30>::new(&code).prepare().unwrap();
    let ds = Segment(S::DS);
    let policy = Policy {
        writable: &[ByteSpan::ALL],
        ..Default::default()
    };
    let verify = |n| {
        image.verify(
            at(pc),
            std::slice::from_ref(&ds),
            &[(ds.clone(), n)],
            &policy,
        )
    };
    verify(1).unwrap();
    assert!(matches!(
        verify(0),
        Err(ImageError::Write {
            input: 0,
            operand: 0,
            part: ImagePart::Instruction(0),
            address: 0
        })
    ));
    assert!(matches!(
        verify(0x10000),
        Err(ImageError::Analysis(AnalysisError::Input(0)))
    ));
    let alias = CodeLocation { seg: 0, off: 1 };
    let duplicate = [
        (pc, code[0].1.clone()),
        (alias, decode_bytes(&[0x90]).unwrap().instruction),
    ];
    assert!(matches!(
        Image::<V30>::new(&duplicate).prepare(),
        Err(ImageError::Overlap(_))
    ));
    // An encoding must fit one segment and one contiguous bus span.
    assert_eq!(
        CodeLocation {
            seg: 0xffff,
            off: 0xf
        }
        .instruction_bytes(2),
        None
    );
    assert_eq!(
        CodeLocation {
            seg: 0,
            off: 0xffff
        }
        .instruction_bytes(2),
        None
    );
    assert_eq!(pc.instruction_bytes(0), None);
}

// SingleStepTests/v30 2ba1d259fa3fc9a334f2825595454d7fc70e539a,
// v1/full/core/{89,8B,58}.MOO.gz. Observed T1 data addresses at cases
// 56, 40 and 865. The second byte returns to offset zero in the
// selected segment. It does not follow the first byte on the bus.
#[test]
fn native_modrm_word_mov_and_pop_wrap_in_the_selected_segment() {
    let regs = [(Word(W::DI), 0xffff), (Segment(S::DS), 0x6bab)];
    for (raw, kind) in [(0x89, Write), (0x8b, Read)] {
        assert_eq!(
            operands(&[raw, 0x15], &regs),
            [
                (kind, Always, Ok(span(0x7baaf, 1))),
                (kind, Always, Ok(span(0x6bab0, 1))),
            ]
        );
    }
    let pop = operands(&[0x58], &[(Word(W::SP), 0xffff), (Segment(S::SS), 0x144a)]);
    assert_eq!(
        pop,
        [
            (Read, Always, Ok(span(0x2449f, 1))),
            (Read, Always, Ok(span(0x144a0, 1))),
        ]
    );
    // Changing the high byte grant to the next physical byte is invalid.
    let a = analysis(&[0x89, 0x15], &regs);
    let wrong = Policy {
        writable: &[span(0x7baaf, 2)],
        ..Policy::default()
    };
    assert_eq!(
        a.verify_memory(&wrong),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Outside {
                bytes: span(0x6bab0, 1)
            }
        })
    );
}

#[test]
fn offset_wrap_evidence_is_limited_to_the_supported_word_transfers() {
    // No assumptions for direct AX moffs, MOV from an immediate,
    // MOV of a segment register, PUSH, or POP to memory.
    let regs = [
        (Word(W::SP), 1),
        (Segment(S::SS), 0x1234),
        (Word(W::DI), 0xffff),
        (Segment(S::DS), 0x1234),
    ];
    for bytes in [
        &[0xa1, 0xff, 0xff][..],
        &[0xa3, 0xff, 0xff],
        &[0xc7, 0x05, 1, 0],
        &[0x8c, 0x05],
        &[0x50],
        &[0x8f, 0x05],
    ] {
        assert!(
            operands(bytes, &regs)
                .iter()
                .any(|(_, _, r)| *r == Err(Error::Unsupported)),
            "{bytes:x?}"
        );
    }
}

// Public operand refinement takes a caller-supplied register reader. A
// value outside its declared view cannot supply an address component.
#[test]
fn a_wide_register_cannot_be_narrowed_to_an_address_byte() {
    use program_analysis::memory::MemoryProfile;
    use v30::Register8;
    let a = analysis(&[0x2e, 0xd7], &[]); // CS:XLAT
    let resolve = |ax, lo, hi| {
        V30::operands_with(&a, 0, |l| match *l {
            Word(W::AX) => Some(ax),
            L::Register8(Register8::BL) => Some(lo),
            L::Register8(Register8::BH) => Some(hi),
            _ => None,
        })
        .unwrap()[0]
            .bytes
    };
    assert_eq!(resolve(0xffff, 0xff, 0xff), Ok(span(0x5687e, 1)));
    for (ax, lo, hi) in [(0x10000, 0, 0), (0, 0x100, 0), (0, 0, 0x100_0000)] {
        assert_eq!(resolve(ax, lo, hi), Err(Error::Unresolved));
    }
    for bad in [Word(W::BX), L::Register8(Register8::AL)] {
        // An invalid explicit source is not an absent source. A valid
        // secondary view must not turn it into a proven address.
        let ops = V30::operands_with(&a, 0, |l| Some(if *l == bad { 65536 } else { 0 })).unwrap();
        assert_eq!(ops[0].bytes, Err(Error::Unresolved));
    }
}

#[test]
fn invalid_reader_values_cannot_become_constants_via_a_transfer() {
    use program_analysis::RegisterProfile;
    for (bytes, dest) in [
        (&[0x83, 0xc3, 0xfe][..], Word(W::BX)),            // ADD BX,-2
        (&[0x8e, 0xd0], Segment(S::SS)),                   // MOV SS,AX
        (&[0x8c, 0xd3], Word(W::BX)),                      // MOV BX,SS
        (&[0x88, 0xc3], L::Register8(v30::Register8::BL)), // MOV BL,AL
    ] {
        let op = decode_bytes(bytes).unwrap().instruction;
        assert_eq!(V30::constant(&op, &at(PC), &dest, |_| Some(65536)), None);
    }
}

// NEC V Series U11301E, LDEA, MOVE, PUSH, POP, ADD and SUB. Use the
// instruction bytes rather than a round trip through the assembler.
fn sequence(raw: &[u8], inputs: &[(L, u32)], regs: &[L]) -> RegisterAnalysis<V30> {
    let mut code = Vec::new();
    let mut n = 0;
    while n < raw.len() {
        let d = decode_bytes(&raw[n..]).unwrap();
        code.push((
            CodeLocation {
                off: n as u16,
                ..PC
            },
            d.instruction,
        ));
        n += d.byte_len;
    }
    RegisterAnalysis::analyze_with_inputs(&code, at(PC), regs, inputs).unwrap()
}

#[test]
fn effective_offsets_and_segment_moves_feed_following_data_operands() {
    use v30::{Location::Register8 as Byte, Register8 as B};
    let raw = [
        0x8d, 0x42, 0xfe, // LEA AX,[BP+SI-2] (no SS needed)
        0x83, 0xc0, 5, // ADD AX,5
        0x48, 0x40, // DEC AX / INC AX
        0x83, 0xe8, 0xfe, // SUB AX,-2
        0x8c, 0xcb, // MOV BX,CS
        0x8e, 0xdb, // MOV DS,BX
        0x88, 0xc7, // MOV BH,AL
        0x8b, 0x17, // MOV DX,[BX]
        0x8d, 0x0e, 0, 0x80, // LEA CX,[8000h]
    ];
    let regs = [
        Word(W::AX),
        Word(W::BX),
        Word(W::BP),
        Word(W::SI),
        Word(W::CX),
        Byte(B::AL),
        Byte(B::AH),
        Byte(B::BH),
        Segment(S::DS),
    ];
    let a = sequence(&raw, &[(Word(W::BP), 0x10), (Word(W::SI), 0xffef)], &regs);
    for (i, expected) in [0xfffd, 2, 1, 2, 4].into_iter().enumerate() {
        assert_eq!(a.after(i, &Word(W::AX)).unwrap().constant, Some(expected));
        assert_eq!(
            a.after(i, &Byte(B::AH)).unwrap().constant,
            Some(expected >> 8)
        );
        assert_eq!(
            a.after(i, &Byte(B::AL)).unwrap().constant,
            Some(expected & 0xff)
        );
    }
    assert_eq!(a.after(6, &Segment(S::DS)).unwrap().constant, Some(0x5678));
    assert_eq!(a.after(7, &Word(W::BX)).unwrap().constant, Some(0x0478));
    assert_eq!(a.memory_operands(8).unwrap()[0].bytes, Ok(span(0x56bf8, 2)));
    assert_eq!(a.after(9, &Word(W::CX)).unwrap().constant, Some(0x8000));
    assert!(a.memory_operands(9).unwrap().is_empty());
}

#[test]
fn stack_operands_use_old_sp_and_a_pop_into_sp_does_not_predict_a_pointer() {
    let sp = Word(W::SP);
    let regs = [sp.clone(), Segment(S::SS)];
    let a = sequence(
        &[0x50, 0x9c, 0x9d, 0x5c, 0x50],
        &[(sp.clone(), 0), (Segment(S::SS), 0x8000)],
        &regs,
    );
    for (i, (address, next)) in [
        (0x8fffe, Some(0xfffe)),
        (0x8fffc, Some(0xfffc)),
        (0x8fffc, Some(0xfffe)),
        (0x8fffe, None),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(a.memory_operands(i).unwrap()[0].bytes, Ok(span(address, 2)));
        assert_eq!(a.after(i, &sp).unwrap().constant, next);
    }
    assert_eq!(
        a.memory_operands(4).unwrap()[0].bytes,
        Err(Error::Unresolved)
    );
}

#[test]
fn only_complete_data_segment_and_word_inputs_can_be_seeded() {
    let code = [(PC, decode_bytes(&[0x90]).unwrap().instruction)];
    for (l, value) in [
        (L::Register8(v30::Register8::AL), 1),
        (Segment(S::CS), 0x5678),
        (Segment(S::ES), 0x10000),
        (Word(W::BX), 0x10000),
    ] {
        assert!(matches!(
            RegisterAnalysis::<V30>::analyze_with_inputs(
                &code,
                at(PC),
                std::slice::from_ref(&l),
                &[(l.clone(), value)]
            ),
            Err(AnalysisError::Input(0))
        ));
    }
}

#[cfg(feature = "v30mz")]
#[test]
fn mz_uses_its_own_admission_while_propagating_the_word_and_segment_state() {
    use v30mz::{V30Mz, decode_bytes};
    // MOV AX,1234h / MOV DS,AX / MOV [BX],CX
    let code = [
        (0, &[0xb8, 0x34, 0x12][..]),
        (3, &[0x8e, 0xd8]),
        (5, &[0x89, 0x0f]),
    ]
    .map(|(off, b)| {
        (
            CodeLocation { off, ..PC },
            decode_bytes(b).unwrap().instruction().clone(),
        )
    });
    let run = |bx| {
        RegisterAnalysis::<V30Mz>::analyze_with_inputs(
            &code,
            at(PC),
            &[Word(W::AX), Word(W::BX), Segment(S::DS)],
            &[(Word(W::BX), bx)],
        )
        .unwrap()
    };
    assert_eq!(
        run(6).memory_operands(2).unwrap()[0].bytes,
        Ok(span(0x12346, 2))
    );
    assert_eq!(
        run(0xffff).memory_operands(2).unwrap()[0].bytes,
        Err(Error::Unsupported)
    );
}

#[test]
fn zero_shift_fetches_a_read_only_byte_but_an_unknown_count_can_write() {
    // Native V30 C0 /4, D2 /4. The MZ does write back at zero.
    let inputs = [(Segment(S::DS), 0x1000)];
    let byte = span(0x11234, 1);
    let policy = Policy {
        readable: &[byte],
        writable: &[],
        protected: &[],
    };
    let stopped = [0xc0, 0x26, 0x34, 0x12, 0];
    assert_eq!(operands(&stopped, &inputs), [(Read, Always, Ok(byte))]);
    analysis(&stopped, &inputs).verify_memory(&policy).unwrap();
    for (bytes, when) in [
        (&[0xd2, 0x26, 0x34, 0x12][..], Conditional),
        (&[0xc0, 0x26, 0x34, 0x12, 32], Always),
    ] {
        assert_eq!(
            operands(bytes, &inputs),
            [(Read, Always, Ok(byte)), (Write, when, Ok(byte))]
        );
        assert!(matches!(
            analysis(bytes, &inputs).verify_memory(&policy),
            Err(Violation::Operand {
                kind: Write,
                reason: Reason::Outside { bytes },
                ..
            }) if bytes == byte
        ));
    }
}
