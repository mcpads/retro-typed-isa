//! Toshiba CPU900H-5, -10, -16 to -21, -42 to -45, -57 to -58,
//! -89 to -90, -100, -110, -119 to -129, -148, -151 and -159.
//! Expectations use bus arithmetic and the manual examples directly.
#![cfg(feature = "tlcs900h")]
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{
        Image, ImageError, ImagePart, MappedError, Policy, Reason, StorageTarget, StorageWindow,
        Violation,
    },
};
use tlcs900h::{
    AnalysisPoint,
    CurrentBank::{self, Known, Unknown},
    CurrentRegister, GeneralRegister,
    ImplicitState::StackPointer,
    Instruction, Location as L,
    OperandSize::{self as Size, Byte, Long, Word},
    RegisterLocation::{Current, Extended},
    Tlcs900H, decode_bytes, encode_bytes,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always, Conditional},
};

const AT: AnalysisPoint = AnalysisPoint::new(0x1000);
const BANK0: AnalysisPoint = AnalysisPoint::with_current_bank(0x1000, 0);
const SP: L = L::Implicit(StackPointer);
type Analysis = RegisterAnalysis<Tlcs900H>;
type Effect = (AccessKind, AccessOccurrence, Result<ByteSpan, Error>);

fn compact(bank: CurrentBank, index: u8, size: Size) -> L {
    L::Register(Current {
        bank,
        register: CurrentRegister::new(index).unwrap(),
        size,
    })
}
fn abs(code: u8, size: Size) -> L {
    L::Register(Extended {
        register: GeneralRegister::new(code).unwrap(),
        size,
    })
}
fn fixed(index: u8) -> L {
    compact(Unknown, index, Long)
}
fn span(first: u32, len: u32) -> ByteSpan {
    ByteSpan::new(first, len).unwrap()
}
fn code(mut bytes: &[u8]) -> Vec<(u32, Instruction)> {
    let mut result = Vec::new();
    let mut pc = AT.location;
    while !bytes.is_empty() {
        let op = decode_bytes(bytes).unwrap();
        let n = op.byte_len();
        assert_eq!(encode_bytes(op.instruction()).unwrap(), bytes[..n]);
        result.push((pc, op.into_instruction()));
        pc += n as u32;
        bytes = &bytes[n..];
    }
    result
}
fn analyze(at: AnalysisPoint, bytes: &[u8], extra: &[L], inputs: &[(L, u32)]) -> Analysis {
    let mut locations = extra.to_vec();
    locations.extend(inputs.iter().map(|&(l, _)| l));
    RegisterAnalysis::analyze_with_inputs(&code(bytes), at, &locations, inputs).unwrap()
}
fn effects(a: &Analysis, i: usize) -> Vec<Effect> {
    a.memory_operands(i)
        .unwrap()
        .into_iter()
        .map(|o| (o.source.kind, o.source.occurrence, o.bytes))
        .collect()
}
fn after(a: &Analysis, i: usize, l: L) -> Option<u32> {
    a.after(i, &l).unwrap().constant
}

#[test]
fn direct_fields_are_unsigned_and_each_direction_wraps_at_the_bus_boundary() {
    for (bytes, addr) in [
        (&[0xe0, 0xff, 0x26][..], 0xff),
        (&[0xe1, 0xff, 0xff, 0x26], 0xffff),
    ] {
        assert_eq!(
            effects(&analyze(AT, bytes, &[], &[]), 0),
            [(Read, Always, Ok(span(addr, 4)))]
        );
    }
    // ADDW (FFFFFFh),1. Check both halves of both the read and the write.
    let a = analyze(AT, &[0xd2, 0xff, 0xff, 0xff, 0x38, 1, 0], &[], &[]);
    let ends = [span(0xff_ffff, 1), span(0, 1)];
    assert_eq!(
        effects(&a, 0),
        [
            (Read, Always, Ok(ends[0])),
            (Read, Always, Ok(ends[1])),
            (Write, Always, Ok(ends[0])),
            (Write, Always, Ok(ends[1])),
        ]
    );
    let ops = a.memory_operands(0).unwrap();
    assert!(std::ptr::eq(ops[0].source, ops[1].source));
    assert!(std::ptr::eq(ops[2].source, ops[3].source));
    let policy = Policy {
        readable: &ends,
        writable: &ends,
        protected: &[],
    };
    a.verify_memory(&policy).unwrap();
    assert_eq!(
        a.verify_memory(&Policy {
            protected: &ends[1..],
            ..policy
        }),
        Err(Violation::Operand {
            input: 0,
            operand: 3,
            kind: Write,
            reason: Reason::Protected {
                region: 0,
                address: 0
            }
        })
    );
}

#[test]
fn signed_displacements_and_register_indices_use_the_full_base() {
    // XIY = 000080FEh. Its low byte is -2, the next byte is -128,
    // and the low word is -32514. XIX is equal to 81010000h.
    let inputs = [(fixed(4), 0x8101_0000), (fixed(5), 0x80fe)];
    for (raw, offset) in [
        (&[0xac, 0x80, 0x26][..], -128),
        (&[0xe3, 0xf1, 0, 0x80, 0x26], -32768),
        (&[0xe3, 3, 0xf0, 0xf4, 0x26], -2),
        (&[0xe3, 3, 0xf0, 0xf5, 0x26], -128),
        (&[0xe3, 7, 0xf0, 0xf4, 0x26], -32514),
    ] {
        let a = analyze(AT, raw, &[fixed(6)], &inputs);
        assert_eq!(
            effects(&a, 0),
            [(Read, Always, Ok(span((65536 + offset) as u32, 4)))]
        );
        assert_eq!(after(&a, 0, fixed(4)), Some(0x8101_0000));
        assert_eq!(after(&a, 0, fixed(6)), None);
    }
    // LDA XIZ,(XIX+IYL) retains all 32 bits. Store through the result.
    let a = analyze(
        AT,
        &[0xf3, 3, 0xf0, 0xf4, 0x36, 0xb6, 0x64],
        &[fixed(6)],
        &inputs,
    );
    assert!(effects(&a, 0).is_empty());
    assert_eq!(after(&a, 0, fixed(6)), Some(0x8100_fffe));
    assert_eq!(effects(&a, 1), [(Write, Always, Ok(span(0xfffe, 4)))]);
}

#[test]
fn manual_address_loads_do_not_read_data_and_ldar_uses_start_plus_four() {
    let ix = fixed(4);
    let a = analyze(
        AT,
        &[0xbd, 0x33, 0x34, 0xf3, 0x13, 0x3e, 0x13, 0x34],
        &[ix],
        &[(fixed(5), 0x123456)],
    );
    assert_eq!(after(&a, 0, ix), Some(0x123489));
    assert_eq!(after(&a, 1, ix), Some(0x2345)); // 1003 + 4 + 133E
    a.verify_memory(&Policy::default()).unwrap();
    let b = analyze(AT, &[0xf3, 0x13, 0xfb, 0xef, 0x34], &[ix], &[]);
    assert_eq!(after(&b, 0, ix), None); // 1004 - 1005 leaves the 24-bit range
    let low = compact(Unknown, 4, Word);
    let c = analyze(AT, &[0xf3, 0x13, 0xfb, 0xef, 0x24], &[low], &[]);
    assert_eq!(after(&c, 0, low), Some(0xffff));
}

#[test]
fn auto_updates_require_agreement_between_encoded_step_and_operand_width() {
    let ix = fixed(4);
    let a = analyze(
        AT,
        &[0xe4, 0xf2, 0x26, 0xe5, 0xf2, 0x26],
        &[fixed(6)],
        &[(ix, 2)],
    );
    for i in [0, 1] {
        assert_eq!(
            effects(&a, i),
            [
                (Read, Always, Ok(span(0xff_fffe, 2))),
                (Read, Always, Ok(span(0, 2)))
            ]
        );
    }
    assert_eq!(after(&a, 0, ix), Some(0xffff_fffe));
    assert_eq!(after(&a, 1, ix), Some(2));
    let b = analyze(
        AT,
        &[0xf5, 0xf1, 0x54, 0xf4, 0xf2, 0x64],
        &[],
        &[(ix, 0xffff_ffff)],
    );
    assert_eq!(after(&b, 0, ix), Some(1));
    assert_eq!(
        effects(&b, 0),
        [
            (Write, Always, Ok(span(0xff_ffff, 1))),
            (Write, Always, Ok(span(0, 1)))
        ]
    );
    assert_eq!(
        effects(&b, 1),
        [
            (Write, Always, Ok(span(0xff_fffd, 3))),
            (Write, Always, Ok(span(0, 1)))
        ]
    );
    // LD XIX,(XIX+) loads unknown data into the address register.
    let c = analyze(AT, &[0xe5, 0xf2, 0x24, 0xa4, 0x26], &[], &[(ix, 0x100)]);
    assert_eq!(after(&c, 0, ix), None);
    assert_eq!(effects(&c, 1), [(Read, Always, Err(Error::Unresolved))]);
    // The operands are encodable but their increments do not match.
    for (op, kind) in [([0xe5, 0xf0, 0x26], Read), ([0xf4, 0xf2, 0x44], Write)] {
        let d = analyze(AT, &op, &[], &[(ix, 0x100)]);
        assert_eq!(after(&d, 0, ix), None);
        assert_eq!(effects(&d, 0), [(kind, Always, Err(Error::Unsupported))]);
    }
}

#[test]
fn writes_to_a_w_and_an_upper_byte_update_the_same_long_before_a_bank_switch() {
    let xwa = compact(Known(0), 0, Long);
    let a = compact(Known(0), 1, Byte);
    let w = compact(Known(0), 0, Byte);
    let program = [
        0x40, 0x33, 0x22, 0x11, 0xff, // LD XWA,FF112233h
        0x21, 0x80, // LD A,80h
        0x20, 0xfe, // LD W,FEh
        0xc7, 0x02, 0x03, 0x01, // LD high half's low byte,1
        0x0c, // INCF to bank 1
        0x40, 0x44, 0x55, 0x66, 0x77, // LD XWA,77665544h
        0xe3, 0xd0, 0x26, // previous XWA
        0xe3, 0xe0, 0x26, // current XWA
        0xe3, 0x00, 0x26, // absolute bank 0
        0x0d, 0xa0, 0x26, // DECF, then current XWA
    ];
    let g = analyze(
        BANK0,
        &program,
        &[xwa, a, w, abs(0, Long), abs(0x10, Long), abs(2, Word)],
        &[],
    );
    assert_eq!(after(&g, 0, a), Some(0x33));
    assert_eq!(after(&g, 0, w), Some(0x22));
    assert_eq!(after(&g, 1, xwa), Some(0xff11_2280));
    assert_eq!(after(&g, 2, xwa), Some(0xff11_fe80));
    assert_eq!(after(&g, 3, abs(2, Word)), Some(0xff01));
    assert_eq!(after(&g, 3, abs(0, Long)), Some(0xff01_fe80));
    for (i, addr) in [
        (6, 0x01_fe80),
        (7, 0x66_5544),
        (8, 0x01_fe80),
        (10, 0x01_fe80),
    ] {
        assert_eq!(effects(&g, i), [(Read, Always, Ok(span(addr, 4)))]);
    }
}

#[test]
fn uncertain_bank_never_reuses_a_stale_constant_or_a_relative_register_name() {
    let bank0 = abs(0, Long);
    // An unknown current bank may have overwritten bank 0.
    let g = analyze(
        AT,
        &[0x40, 1, 0, 0, 0, 0xe3, 0, 0x26],
        &[],
        &[(bank0, 0x1234)],
    );
    assert_eq!(after(&g, 0, bank0), None);
    assert_eq!(effects(&g, 1), [(Read, Always, Err(Error::Unresolved))]);
    // Restoring SR loses RFP. Fixed XIX remains valid through both changes.
    let ix = compact(Known(0), 4, Long);
    let xwa = compact(Known(0), 0, Long);
    let g = analyze(
        BANK0,
        &[0x03, 0xa0, 0x26, 0x0c, 0xa4, 0x26],
        &[],
        &[(xwa, 0x9000), (ix, 0x4321), (SP, 0x600)],
    );
    assert_eq!(effects(&g, 1), [(Read, Always, Err(Error::Unresolved))]);
    assert_eq!(effects(&g, 3), [(Read, Always, Ok(span(0x4321, 4)))]);
    let items = code(&[0]);
    for reg in [
        compact(Unknown, 0, Long),
        abs(0xd0, Long),
        abs(0xe0, Long),
        abs(1, Word),
    ] {
        assert!(matches!(
            Analysis::analyze(&items, AT, &[reg]),
            Err(AnalysisError::Register(0))
        ));
    }
    // Reject two independent initial values for the same bits.
    for alias in [bank0, compact(Known(0), 1, Byte), abs(0, Word)] {
        assert!(matches!(
            Analysis::analyze_with_inputs(&items, BANK0, &[xwa, alias], &[(xwa, 0), (alias, 1)]),
            Err(AnalysisError::Input(1))
        ));
    }
    for alias in [abs(0xfc, Long), fixed(7)] {
        assert!(matches!(
            Analysis::analyze_with_inputs(&items, AT, &[SP, alias], &[(SP, 0), (alias, 1)]),
            Err(AnalysisError::Input(1))
        ));
    }
}

#[test]
fn stack_widths_follow_the_transferred_operand_including_signed_retd() {
    let a = analyze(
        AT,
        &[0x14, 0x18, 0x02, 0x03, 0x19, 0x15],
        &[abs(0xfc, Long), fixed(7)],
        &[(SP, 0x100)],
    );
    for (i, kind, addr, len, next) in [
        (0, Write, 0xff, 1, 0xff),
        (1, Write, 0xfe, 1, 0xfe),
        (2, Write, 0xfc, 2, 0xfc),
        (3, Read, 0xfc, 2, 0xfe),
        (4, Read, 0xfe, 1, 0xff),
        (5, Read, 0xff, 1, 0x100),
    ] {
        assert_eq!(effects(&a, i), [(kind, Always, Ok(span(addr, len)))]);
        for alias in [SP, abs(0xfc, Long), fixed(7)] {
            assert_eq!(after(&a, i, alias), Some(next));
        }
    }
    // CALR -4 writes a long return address. RETD -6 pops four bytes
    // before applying the signed adjustment. RETI reads the whole frame.
    for (raw, kind, addr, len, next) in [
        (&[0x1e, 0xfc, 0xff][..], Write, 0xfc, 4, 0xfc),
        (&[0x0f, 0xfa, 0xff], Read, 0x100, 4, 0xfe),
        (&[0x07], Read, 0x100, 6, 0x106),
    ] {
        let a = analyze(AT, raw, &[], &[(SP, 0x100)]);
        assert_eq!(effects(&a, 0), [(kind, Always, Ok(span(addr, len)))]);
        assert_eq!(after(&a, 0, SP), Some(next));
    }
}

#[test]
fn the_same_condition_guards_call_and_return_stack_effects() {
    for (prefix, opcode, kind, address, next) in [
        (0xb4, 0xe0, Write, 0xfc, 0xfc),
        (0xb0, 0xf0, Read, 0x100, 0x104),
    ] {
        let run = |cc: u8| analyze(AT, &[prefix, opcode + cc], &[], &[(SP, 0x100)]);
        let no = run(0);
        assert!(effects(&no, 0).is_empty());
        assert_eq!(after(&no, 0, SP), Some(0x100));
        no.verify_memory(&Policy::default()).unwrap();
        let yes = run(8);
        assert_eq!(effects(&yes, 0), [(kind, Always, Ok(span(address, 4)))]);
        assert_eq!(after(&yes, 0, SP), Some(next));
        let maybe = run(6); // Z
        assert_eq!(
            effects(&maybe, 0),
            [(kind, Conditional, Ok(span(address, 4)))]
        );
        assert_eq!(after(&maybe, 0, SP), None);
        assert_eq!(
            maybe.verify_memory(&Policy::default()),
            Err(Violation::Operand {
                input: 0,
                operand: 0,
                kind,
                reason: Reason::Outside {
                    bytes: span(address, 4)
                }
            })
        );
    }
    let call = analyze(AT, &[0xb4, 0xe6], &[], &[(SP, 0x100)]);
    assert!(matches!(
        call.verify_memory(&Policy {
            writable: &[span(0, 0x200)],
            protected: &[span(0xff, 1)],
            readable: &[]
        }),
        Err(Violation::Operand {
            kind: Write,
            reason: Reason::Protected { address: 0xff, .. },
            ..
        })
    ));
}

#[test]
fn link_allocates_after_saving_and_unlink_uses_the_frame_not_incoming_xsp() {
    // CPU900H-100 manual example with a different XSP before UNLK.
    let iz = fixed(6);
    let raw = [0xee, 0x0c, 0xc0, 0xff, 0x47, 0, 0xe0, 0, 0, 0xee, 0x0d];
    let a = analyze(AT, &raw, &[], &[(SP, 0x280), (iz, 0x290)]);
    assert_eq!(effects(&a, 0), [(Write, Always, Ok(span(0x27c, 4)))]);
    assert_eq!(after(&a, 0, SP), Some(0x23c));
    assert_eq!(after(&a, 0, iz), Some(0x27c));
    assert_eq!(after(&a, 1, SP), Some(0xe000));
    assert_eq!(effects(&a, 2), [(Read, Always, Ok(span(0x27c, 4)))]);
    assert_eq!(after(&a, 2, SP), Some(0x280));
    assert_eq!(after(&a, 2, iz), None);
    let unknown = analyze(AT, &[0xee, 0x0d], &[], &[(SP, 0x200)]);
    assert_eq!(
        effects(&unknown, 0),
        [(Read, Always, Err(Error::Unresolved))]
    );
    assert_eq!(after(&unknown, 0, SP), None);
}

#[test]
fn mula_retains_two_separate_reads_and_a_possible_destination_conflict() {
    let de = compact(Known(0), 2, Long);
    let hl = compact(Known(0), 3, Long);
    let ix = compact(Known(0), 4, Long);
    let inputs = [(de, 0x100), (hl, 0x200), (ix, 0x5000_0000)];
    let a = analyze(BANK0, &[0xdc, 0x19], &[], &inputs);
    assert_eq!(
        effects(&a, 0),
        [
            (Read, Always, Ok(span(0x100, 2))),
            (Read, Always, Ok(span(0x200, 2)))
        ]
    );
    assert_eq!(after(&a, 0, hl), Some(0x1fe));
    assert_eq!(after(&a, 0, ix), None);
    let b = analyze(BANK0, &[0xdb, 0x19], &[], &inputs);
    assert_eq!(after(&b, 0, hl), None);
    let c = analyze(BANK0, &[0xdc, 0x19], &[], &inputs[1..]);
    assert_eq!(
        effects(&c, 0),
        [
            (Read, Always, Err(Error::Unresolved)),
            (Read, Always, Ok(span(0x200, 2)))
        ]
    );
}

#[test]
fn unsupported_transfers_keep_every_operand_including_a_separate_interrupt_vector() {
    let unsupported = Err(Error::Unsupported);
    for bytes in [&[0xc5, 0xfc, 4], &[0xf4, 0xfc, 4]] {
        let a = analyze(AT, bytes, &[], &[(SP, 0x100)]);
        assert_eq!(
            effects(&a, 0),
            [(Read, Always, unsupported), (Write, Always, unsupported)]
        );
        assert_eq!(after(&a, 0, SP), None);
    }
    let interrupt = analyze(AT, &[0xfb], &[], &[(SP, 2)]);
    assert_eq!(
        effects(&interrupt, 0),
        [
            (Write, Always, Ok(span(0xff_fffc, 4))),
            (Write, Always, Ok(span(0, 2))),
            (Read, Always, unsupported),
        ]
    );
    assert_eq!(after(&interrupt, 0, SP), Some(0xffff_fffc));
    let all = [span(0, 0x100_0000)];
    let policy = Policy {
        writable: &all,
        readable: &all,
        protected: &[],
    };
    assert_eq!(
        interrupt.verify_memory(&policy),
        Err(Violation::Operand {
            input: 0,
            operand: 2,
            kind: Read,
            reason: Reason::Address(Error::Unsupported)
        })
    );

    // Repeating block forms require all elements. The memory facts
    // supplied by the profile describe only one element.
    for (raw, count) in [([0x85, 0x11], 2), ([0x94, 0x17], 1)] {
        let a = analyze(AT, &raw, &[], &[(fixed(4), 0x100), (fixed(5), 0x200)]);
        let ops = effects(&a, 0);
        assert_eq!(ops.len(), count);
        assert_eq!(ops[0], (Read, Always, unsupported));
        if count == 2 {
            assert_eq!(ops[1], (Write, Always, unsupported));
        }
        assert!(a.verify_memory(&policy).is_err());
    }
}

#[test]
fn single_element_copy_and_conditional_memory_bit_write_keep_their_roles() {
    let ix = compact(Known(0), 4, Long);
    let iy = compact(Known(0), 5, Long);
    let bc = compact(Known(0), 1, Long);
    let a = analyze(
        BANK0,
        &[0x95, 0x10],
        &[],
        &[(ix, 0x100), (iy, 0x200), (bc, 0x4810_0000)],
    );
    assert_eq!(
        effects(&a, 0),
        [
            (Read, Always, Ok(span(0x200, 2))),
            (Write, Always, Ok(span(0x100, 2)))
        ]
    );
    assert_eq!(after(&a, 0, ix), Some(0x102));
    assert_eq!(after(&a, 0, iy), Some(0x202));
    assert_eq!(after(&a, 0, bc), Some(0x4810_ffff));
    // CPU900H-145. Only a selector inside the byte performs the
    // merge. A possible merge requires both permissions.
    let b = analyze(AT, &[0xf3, 0xfc, 0x2c], &[], &[(SP, 0x201)]);
    assert_eq!(
        effects(&b, 0),
        [
            (Read, Conditional, Ok(span(0x201, 1))),
            (Write, Conditional, Ok(span(0x201, 1)))
        ]
    );
    assert!(matches!(
        b.verify_memory(&Policy {
            readable: &[span(0x201, 1)],
            ..Policy::default()
        }),
        Err(Violation::Operand {
            operand: 1,
            kind: Write,
            ..
        })
    ));
}

#[test]
fn image_rejects_unrepresentable_code_and_literals_even_if_unreached() {
    let nop = decode_bytes(&[0]).unwrap().into_instruction();
    let push = decode_bytes(&[9, 2]).unwrap().into_instruction();
    for detached in [(0xff_ffff, push), (0x100_0000, nop)] {
        let items = [(0, nop), detached];
        assert!(matches!(
            Image::<Tlcs900H>::new(&items).prepare(),
            Err(ImageError::Analysis(AnalysisError::Encoding(1)))
        ));
    }
    Image::<Tlcs900H>::new(&[(0xff_ffff, nop)])
        .prepare()
        .unwrap();
    let items = [(0, nop)];
    Image::<Tlcs900H>::new(&items)
        .with_literals(&[(0xff_fffc, [0; 4])])
        .prepare()
        .unwrap();
    assert!(matches!(
        Image::<Tlcs900H>::new(&items)
            .with_literals(&[(0x100_0000, [0; 4])])
            .prepare(),
        Err(ImageError::Analysis(AnalysisError::Literal(0x100_0000)))
    ));
}

#[test]
fn storage_aliases_and_both_pieces_of_a_wrapped_store_protect_detached_code() {
    let mut items = code(&[0xb4, 0x60]); // LD (XIX),XWA
    items.push((0, decode_bytes(&[0]).unwrap().into_instruction()));
    let regs = [fixed(4)];
    let policy = Policy {
        writable: &[span(0, 0x100_0000)],
        ..Policy::default()
    };
    let image = Image::<Tlcs900H>::new(&items).prepare().unwrap();
    assert!(matches!(
        image.verify(AT, &regs, &[(regs[0], 0x12ff_fffd)], &policy),
        Err(ImageError::Write {
            input: 0,
            operand: 1,
            address: 0,
            part: ImagePart::Instruction(1)
        })
    ));
    let windows = [
        StorageWindow {
            logical: span(0, 0x1100),
            space: 0,
            offset: 0,
        },
        StorageWindow {
            logical: span(0x3000, 4),
            space: 0,
            offset: 0xffd,
        },
    ];
    let mapped = image.map_storage(&windows, &policy).unwrap();
    assert!(matches!(
        mapped.verify(AT, &regs, &[(regs[0], 0x8100_3000)]),
        Err(MappedError::Alias {
            input: 0,
            operand: 0,
            address: 0x3003,
            alias: 0x1000,
            target: StorageTarget::Image(ImagePart::Instruction(0))
        })
    ));
}

#[test]
fn register_moves_partial_writes_and_unknown_loads_change_future_address_proofs() {
    let ix = fixed(4);
    let iy = fixed(5);
    let iz = fixed(6);
    // Set XIX, copy it both ways, then update a word, a byte and a long.
    // LD A,(XIY+) cannot write XIY itself, even at unknown RFP.
    let raw = [
        0x44, 0xff, 0xff, 0x34, 0x92, 0xec, 0x8d, 0xee, 0x9d, 0xdd, 0x61, 0xc7, 0xf5, 0x03, 0x80,
        0xed, 0xc8, 2, 0, 0, 0, 0xc5, 0xf4, 0x21, 0xb5, 0x64, 0x94, 0x25, 0xb5, 0x64,
    ];
    let a = analyze(AT, &raw, &[ix, iy, iz], &[]);
    assert_eq!(after(&a, 1, iy), Some(0x9234_ffff));
    assert_eq!(after(&a, 2, iz), Some(0x9234_ffff));
    assert_eq!(after(&a, 3, iy), Some(0x9234_0000));
    assert_eq!(after(&a, 4, iy), Some(0x9234_8000));
    assert_eq!(after(&a, 5, iy), Some(0x9234_8002));
    assert_eq!(effects(&a, 6), [(Read, Always, Ok(span(0x34_8002, 1)))]);
    assert_eq!(effects(&a, 7), [(Write, Always, Ok(span(0x34_8003, 4)))]);
    assert_eq!(after(&a, 8, iy), None);
    assert_eq!(effects(&a, 9), [(Write, Always, Err(Error::Unresolved))]);
}

#[test]
fn a_join_requires_permission_for_both_possible_store_addresses() {
    // JR Z,second / LD XIX,2000h / JR store / second: LD XIX,3000h / store: LD (XIX),A
    let raw = [
        0x66, 7, 0x44, 0, 0x20, 0, 0, 0x68, 5, 0x44, 0, 0x30, 0, 0, 0xb4, 0x41,
    ];
    let a = analyze(AT, &raw, &[fixed(4)], &[]);
    let index = (0..5)
        .find(|&i| a.graph().input_index(i) == Some(4))
        .unwrap();
    assert_eq!(
        a.values_before(index, &fixed(4)),
        Some(&[0x2000, 0x3000][..])
    );
    assert_eq!(
        effects(&a, index),
        [(Write, Always, Err(Error::Unresolved))]
    );
    assert_eq!(a.memory_cases(index).unwrap().alternatives().len(), 2);
    let writable = [span(0x2000, 1), span(0x3000, 1)];
    a.verify_memory(&Policy {
        writable: &writable,
        ..Policy::default()
    })
    .unwrap();
    assert_eq!(
        a.verify_memory(&Policy {
            writable: &writable[..1],
            ..Policy::default()
        }),
        Err(Violation::Operand {
            input: 4,
            operand: 0,
            kind: Write,
            reason: Reason::Outside { bytes: writable[1] }
        })
    );
}

#[path = "tlcs900h/guards.rs"]
mod guards;
