//! Hudson's software manual §§2–4 and hardware manual §§2.1–2.2.
//! All addresses in this file are logical, including the stack and vector.
#![cfg(feature = "huc6280")]
use huc6280::{
    AnalysisPoint, HuC6280,
    Location::{self, MemoryPageRegister as Mpr, Register},
    RegisterLocation::{Accumulator, StackPointer, X, Y},
    TState, decode_bytes,
};
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{Always, Conditional},
};

const A: Location = Register(Accumulator);
const S: Location = Register(StackPointer);
const RX: Location = Register(X);
const RY: Location = Register(Y);

fn analyze(bytes: &[u8], inputs: &[(Location, u32)]) -> RegisterAnalysis<HuC6280> {
    let mut code = Vec::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let ins = decode_bytes(&bytes[offset..]).unwrap();
        code.push((0x8000 + offset as u16, ins));
        offset += ins.encoded_len();
    }
    let locations = [A, RX, RY, S, Mpr(0), Mpr(1), Mpr(7)];
    RegisterAnalysis::analyze_with_inputs(
        &code,
        AnalysisPoint::new(0x8000, TState::Clear),
        &locations,
        inputs,
    )
    .unwrap()
}

fn region(base: u32, len: u32) -> ByteSpan {
    ByteSpan::new(base, len).unwrap()
}

fn accesses(
    a: &RegisterAnalysis<HuC6280>,
    index: usize,
) -> Vec<(AccessKind, Result<ByteSpan, Error>)> {
    a.memory_operands(index)
        .unwrap()
        .iter()
        .map(|op| (op.source.kind, op.bytes))
        .collect()
}

#[test]
fn page_registers_use_the_incoming_accumulator_and_only_the_selected_bank() {
    // LDA #$fe / TAM #$81 / CLA / TAM #0 / TMA #$80 / TAX / INX / STA $ff,X
    let a = analyze(
        &[
            0xa9, 0xfe, 0x53, 0x81, 0x62, 0x53, 0, 0x43, 0x80, 0xaa, 0xe8, 0x95, 0xff,
        ],
        &[(Mpr(1), 3)],
    );
    for r in [Mpr(0), Mpr(7)] {
        assert_eq!(a.before(1, &r).unwrap().constant, None);
        assert_eq!(a.after(3, &r).unwrap().constant, Some(0xfe));
    }
    assert_eq!(a.after(3, &Mpr(1)).unwrap().constant, Some(3));
    assert_eq!(a.before(4, &A).unwrap().constant, Some(0));
    assert_eq!(a.after(4, &A).unwrap().constant, Some(0xfe));
    assert_eq!(accesses(&a, 7), [(Write, Ok(region(0x20fe, 1)))]);

    // A load is not an immediate. Lose the selected page even if it
    // had an exact input. Other pages keep their independently bound bytes.
    let b = analyze(
        &[0xa5, 0x00, 0x53, 0x02, 0x43, 0x02],
        &[(A, 0x97), (Mpr(0), 43), (Mpr(1), 7)],
    );
    assert_eq!(b.values_after(1, &Mpr(1)), None);
    assert_eq!(b.values_after(2, &A), None);
    assert_eq!(b.after(2, &Mpr(0)).unwrap().constant, Some(43));
}

#[test]
fn byte_registers_reject_wider_bindings_and_invalid_page_selectors() {
    let at = AnalysisPoint::new(0x100, TState::Clear);
    let check = |l, n| {
        RegisterAnalysis::<HuC6280>::analyze_with_inputs(
            &[(0x100, decode_bytes(&[0xea]).unwrap())],
            at,
            &[l],
            &[(l, n)],
        )
    };
    for l in [A, RX, RY, S, Mpr(7)] {
        check(l, 255).unwrap();
        assert!(matches!(check(l, 256), Err(AnalysisError::Input(0))));
    }
    assert!(matches!(check(Mpr(8), 0), Err(AnalysisError::Register(0))));
    for mask in [0, 0x81] {
        let tma = decode_bytes(&[0x43, mask]).unwrap();
        assert!(matches!(
            RegisterAnalysis::<HuC6280>::analyze(&[(0x100, tma)], at, &[A]),
            Err(AnalysisError::Flow(_))
        ));
    }
}

#[test]
fn register_exchanges_keep_both_sources_and_index_at_the_selected_width() {
    // SAX / SAY / SXY / STX $ff,Y / STA $ffff,X / TST #0,$ffff,X
    let a = analyze(
        &[
            0x22, 0x42, 0x02, 0x96, 0xff, 0x9d, 0xff, 0xff, 0xb3, 0, 0xff, 0xff,
        ],
        &[(A, 2), (RX, 3), (RY, 5)],
    );
    let values = |i| [A, RX, RY].map(|r| a.after(i, &r).unwrap().constant.unwrap());
    assert_eq!(values(0), [3, 2, 5]);
    assert_eq!(values(1), [5, 2, 3]);
    assert_eq!(values(2), [5, 3, 2]);
    assert_eq!(accesses(&a, 3), [(Write, Ok(region(0x2001, 1)))]);
    assert_eq!(accesses(&a, 4), [(Write, Ok(region(2, 1)))]);
    assert_eq!(accesses(&a, 5), [(Read, Ok(region(2, 1)))]);
}

#[test]
fn known_pointer_bytes_are_distinct_from_the_contents_they_select() {
    // LDA ($fe,X) with X=1, STA ($ff),Y and LDA ($ff)
    for (opcode, base, kind) in [(0xa1, 0xfe, Read), (0x91, 0xff, Write), (0xb2, 0xff, Read)] {
        let a = analyze(&[opcode, base], &[(RX, 1), (RY, 2)]);
        assert_eq!(
            accesses(&a, 0),
            [
                (Read, Ok(region(0x20ff, 1))),
                (Read, Ok(region(0x2000, 1))),
                (kind, Err(Error::Unresolved))
            ]
        );
        assert!(matches!(
            a.verify_memory(&Policy {
                readable: &[ByteSpan::ALL],
                writable: &[ByteSpan::ALL],
                protected: &[]
            }),
            Err(Violation::Operand {
                operand: 2,
                reason: Reason::Address(Error::Unresolved),
                ..
            })
        ));
    }
    // Indirect control flow only reads the pointer. Even an absolute
    // pointer crossing $ffff still needs permission for the high byte.
    for (opcode, lo) in [(0x6c, 0xff), (0x7c, 0xfe)] {
        let a = analyze(&[opcode, lo, 0xff], &[(RX, 1)]);
        assert_eq!(
            accesses(&a, 0),
            [(Read, Ok(region(0xffff, 1))), (Read, Ok(region(0, 1)))]
        );
        assert!(matches!(
            a.verify_memory(&Policy {
                readable: &[region(0xffff, 1)],
                ..Policy::default()
            }),
            Err(Violation::Operand {
                operand: 1,
                reason: Reason::Outside { .. },
                ..
            })
        ));
    }
}

#[test]
fn stack_and_vector_are_separate_including_both_page_boundaries() {
    // BRK pushes PCH, PCL and P before reading the vector.
    let a = analyze(&[0x00], &[(S, 1)]);
    assert_eq!(
        accesses(&a, 0),
        [
            (Write, Ok(region(0x2100, 2))),
            (Write, Ok(region(0x21ff, 1))),
            (Read, Ok(region(0xfff6, 2)))
        ]
    );
    assert_eq!(a.after(0, &S).unwrap().constant, Some(0xfe));
    let b = analyze(&[0x40], &[(S, 0xfe)]); // RTI
    assert_eq!(
        accesses(&b, 0),
        [(Read, Ok(region(0x21ff, 1))), (Read, Ok(region(0x2100, 2)))]
    );
    assert_eq!(b.after(0, &S).unwrap().constant, Some(1));
    // TXS / PHA / TSX / PLA / JSR uses explicit S with no inferred stack data.
    let c = analyze(&[0x9a, 0x48, 0xba, 0x68, 0x20, 0, 0x70], &[(RX, 0), (A, 3)]);
    assert_eq!(accesses(&c, 1), [(Write, Ok(region(0x2100, 1)))]);
    assert_eq!(c.after(2, &RX).unwrap().constant, Some(255));
    assert_eq!(accesses(&c, 3), [(Read, Ok(region(0x2100, 1)))]);
    assert_eq!(c.after(3, &A).unwrap().constant, None);
    assert_eq!(
        accesses(&c, 4),
        [
            (Write, Ok(region(0x2100, 1))),
            (Write, Ok(region(0x21ff, 1)))
        ]
    );
    assert_eq!(c.after(4, &S).unwrap().constant, Some(0xfe));
    assert_eq!(
        accesses(&analyze(&[0x60], &[]), 0),
        [(Read, Err(Error::Unresolved))]
    );
}

#[test]
fn set_targets_memory_and_plp_retains_both_possible_targets() {
    // SET / ORA #$80 / ORA #1 / PLP / ORA #4
    let a = analyze(
        &[0xf4, 0x09, 0x80, 0x09, 1, 0x28, 0x09, 4],
        &[(A, 2), (RX, 7), (S, 4)],
    );
    for (i, occurrence) in [(1, Always), (4, Conditional)] {
        assert_eq!(
            accesses(&a, i),
            [
                (Read, Ok(region(0x2007, 1))),
                (Write, Ok(region(0x2007, 1)))
            ]
        );
        assert!(
            a.memory_operands(i)
                .unwrap()
                .iter()
                .all(|op| op.source.occurrence == occurrence)
        );
    }
    assert!(accesses(&a, 2).is_empty());
    assert_eq!(a.after(1, &A).unwrap().constant, Some(2));
    assert_eq!(a.after(2, &A).unwrap().constant, Some(3));
    assert_eq!(a.after(4, &A).unwrap().constant, None);
    let b = analyze(&[0x28, 0x49, 7], &[(RX, 4), (S, 0)]);
    assert!(matches!(
        b.verify_memory(&Policy {
            readable: &[ByteSpan::ALL],
            ..Policy::default()
        }),
        Err(Violation::Operand {
            input: 1,
            kind: Write,
            ..
        })
    ));
}

#[test]
fn block_payloads_and_ports_never_receive_an_ordinary_grant() {
    let p = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    };
    for opcode in [0x03, 0x13, 0x23] {
        let a = analyze(&[opcode, 9], &[]);
        assert_eq!(accesses(&a, 0), [(Write, Err(Error::Unsupported))]);
        assert!(a.verify_memory(&p).is_err());
    }
    for opcode in [0x73, 0xc3, 0xf3, 0xe3, 0xd3] {
        // Copying into the temporary save area can change a restored register.
        let a = analyze(
            &[opcode, 0, 0x40, 0, 0x21, 1, 0],
            &[(A, 1), (RX, 2), (RY, 3), (S, 2)],
        );
        assert_eq!(
            accesses(&a, 0),
            [
                (Write, Ok(region(0x2100, 3))),
                (Read, Ok(region(0x2100, 3))),
                (Read, Err(Error::Unsupported)),
                (Write, Err(Error::Unsupported))
            ]
        );
        assert!(matches!(
            a.verify_memory(&p),
            Err(Violation::Operand {
                reason: Reason::Address(Error::Unsupported),
                ..
            })
        ));
        for r in [A, RX, RY] {
            assert_eq!(a.values_after(0, &r), None);
        }
        assert_eq!(a.after(0, &S).unwrap().constant, Some(2));
    }
}

#[test]
fn a_bypass_cannot_hide_a_changed_or_unknown_page_at_a_join() {
    // BEQ +4 / LDA #$12 (or LDA $12) / TAM #2 / TMA #2 / TAX / STA $ff,X.
    // The taken path still has the input bank. The other path has
    // either the new bank number or the contents of unknown memory.
    for load in [0xa9, 0xa5] {
        let a = analyze(
            &[0xf0, 4, load, 0x12, 0x53, 2, 0x43, 2, 0xaa, 0x95, 0xff],
            &[(Mpr(1), 0x34)],
        );
        let index = |pc| {
            a.graph()
                .facts()
                .instructions()
                .iter()
                .position(|item| item.point.location == pc)
                .unwrap()
        };
        let tma = index(0x8006);
        let store = index(0x8009);
        assert_eq!(a.before(tma, &Mpr(1)).unwrap().constant, None);
        let p = Policy {
            readable: &[ByteSpan::ALL],
            writable: &[region(0x2011, 1), region(0x2033, 1)],
            protected: &[],
        };
        if load == 0xa9 {
            assert_eq!(a.values_before(tma, &Mpr(1)), Some(&[0x12, 0x34][..]));
            assert_eq!(a.values_before(store, &RX), Some(&[0x12, 0x34][..]));
            a.verify_memory(&p).unwrap();
            assert!(matches!(
                a.verify_memory(&Policy {
                    protected: &[region(0x2011, 1)],
                    ..p
                }),
                Err(Violation::Operand {
                    input: 5,
                    reason: Reason::Protected {
                        address: 0x2011,
                        ..
                    },
                    ..
                })
            ));
        } else {
            assert_eq!(a.values_before(tma, &Mpr(1)), None);
            assert_eq!(a.values_before(store, &RX), None);
            assert!(matches!(
                a.verify_memory(&p),
                Err(Violation::Operand {
                    input: 5,
                    reason: Reason::Address(Error::Unresolved),
                    ..
                })
            ));
        }
    }
}
