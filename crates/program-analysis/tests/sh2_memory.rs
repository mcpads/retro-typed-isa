//! SH-1/SH-2/SH-DSP Software Manual §§5–6. SH-2 uses big-endian
//! image words and has no SH-4 register bank.
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use sh2::{Instruction as I, Location::Register, Register as R, Sh2};
use typed_isa_core::AccessKind::{Read, Write};

#[test]
fn stack_saves_and_restores_use_each_incoming_sp() {
    let push = I::MovLStorePreDec {
        rm: R::R3,
        rn: R::R15,
    };
    let pop = I::MovLLoadPostInc {
        rm: R::R15,
        rn: R::R3,
    };
    let code = [
        (0x1000, push),
        (0x1002, I::StsLPr { rn: R::R15 }),
        (0x1004, I::LdsLPr { rm: R::R15 }),
        (0x1006, pop),
    ];
    let sp = Register(R::R15);
    let a = RegisterAnalysis::<Sh2>::analyze_with_inputs(&code, 0x1000, &[sp], &[(sp, 0x2008)])
        .unwrap();
    for (i, (kind, addr)) in [
        (Write, 0x2004),
        (Write, 0x2000),
        (Read, 0x2000),
        (Read, 0x2004),
    ]
    .into_iter()
    .enumerate()
    {
        let ops = a.memory_operands(i).unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].source.kind, kind);
        assert_eq!(ops[0].bytes, Ok(ByteSpan::new(addr, 4).unwrap()));
    }
    assert_eq!(a.after(3, &sp).unwrap().constant, Some(0x2008));
    let all = &[ByteSpan::ALL];
    let block = Policy {
        readable: all,
        writable: all,
        protected: &[ByteSpan::new(0x2003, 1).unwrap()],
    };
    assert!(matches!(
        a.verify_memory(&block),
        Err(Violation::Operand {
            input: 1,
            reason: Reason::Protected {
                address: 0x2003,
                ..
            },
            ..
        })
    ));
}

#[test]
fn literal_to_same_register_load_loses_the_pointer_and_mac_counts_twice() {
    let r = Register(R::R2);
    let ops = [
        (0x1000, I::MovLPcRel { disp: 3, rn: R::R2 }),
        (
            0x1002,
            I::MacW {
                rm: R::R2,
                rn: R::R2,
            },
        ),
        (
            0x1004,
            I::MovLLoadPostInc {
                rm: R::R2,
                rn: R::R2,
            },
        ),
        (0x1006, I::Tas { rn: R::R2 }),
    ];
    let a = RegisterAnalysis::<Sh2>::analyze_with_literals(
        &ops,
        0x1000,
        &[r],
        &[(0x1010, 0x4000u32.to_be_bytes())],
    )
    .unwrap();
    let spans = |i| {
        a.memory_operands(i)
            .unwrap()
            .into_iter()
            .map(|x| x.bytes)
            .collect::<Vec<_>>()
    };
    let span = |addr, width| Ok(ByteSpan::new(addr, width).unwrap());
    assert_eq!(spans(0), [span(0x1010, 4)]);
    assert_eq!(spans(1), [span(0x4000, 2), span(0x4002, 2)]);
    assert_eq!(spans(2), [span(0x4004, 4)]);
    assert_eq!(spans(3), [Err(Error::Unresolved); 2]);
    assert_eq!(a.after(2, &r).unwrap().constant, None);
}

#[test]
fn exception_frames_stay_unresolved_even_with_readable_memory() {
    let a = RegisterAnalysis::<Sh2>::analyze(&[(0x1000, I::Rte), (0x1002, I::Nop)], 0x1000, &[])
        .unwrap();
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Err(Error::Unsupported)
    );
    assert!(
        a.verify_memory(&Policy {
            readable: &[ByteSpan::ALL],
            ..Policy::default()
        })
        .is_err()
    );
}

#[test]
fn gbr_binding_and_explicit_replacement_are_distinct() {
    use sh2::Location::Gbr;
    let r2 = Register(R::R2);
    let r3 = Register(R::R3);
    let op = I::MovLGbrLoad { disp: 2 };
    let code = [
        (0x1000, op),
        (0x1002, I::StcGbr { rn: R::R2 }),
        (0x1004, I::LdcGbr { rm: R::R3 }),
        (0x1006, op),
    ];
    let a = RegisterAnalysis::<Sh2>::analyze_with_inputs(
        &code,
        0x1000,
        &[Gbr, r2, r3],
        &[(Gbr, 0x4000), (r3, 0x5000)],
    )
    .unwrap();
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Ok(ByteSpan::new(0x4008, 4).unwrap())
    );
    assert_eq!(a.after(1, &r2).unwrap().constant, Some(0x4000));
    assert_eq!(
        a.memory_operands(3).unwrap()[0].bytes,
        Ok(ByteSpan::new(0x5008, 4).unwrap())
    );
}

fn vector(a: &RegisterAnalysis<Sh2>, index: usize) -> Result<ByteSpan, Error> {
    let ops = a.memory_operands(index).unwrap();
    let mut reads = ops.iter().filter(|x| x.source.kind == Read);
    let result = reads.next().expect("TRAPA fetches a handler address").bytes;
    assert!(reads.next().is_none());
    result
}

#[test]
fn trapa_vector_is_one_long_at_vbr_plus_four_times_the_unsigned_immediate() {
    // SH-1/SH-2 Programming Manual §6.67. The handler address itself
    // remains unknown without the data at the vector location.
    use sh2::Location::Vbr;
    for imm in 0..=255 {
        let code = [(0x1000, I::Trapa { imm })];
        let a = RegisterAnalysis::<Sh2>::analyze(&code, 0x1000, &[]).unwrap();
        assert_eq!(vector(&a, 0), Err(Error::Unresolved));
        let start = 0xffff_fc00;
        let a =
            RegisterAnalysis::<Sh2>::analyze_with_inputs(&code, 0x1000, &[Vbr], &[(Vbr, start)])
                .unwrap();
        assert_eq!(
            vector(&a, 0),
            Ok(ByteSpan::new(start + u32::from(imm) * 4, 4).unwrap())
        );
    }
}

#[test]
fn vbr_transfers_replace_the_entry_value_and_check_vector_addresses() {
    use sh2::Location::Vbr;
    let r2 = Register(R::R2);
    let r3 = Register(R::R3);
    let code = [
        (0x1000, I::StcVbr { rn: R::R2 }),
        (0x1002, I::LdcVbr { rm: R::R3 }),
        (0x1004, I::Trapa { imm: 1 }),
    ];
    for (base, expected) in [
        (0x5000, Ok(ByteSpan::new(0x5004, 4).unwrap())),
        (
            0x5002,
            Err(Error::Misaligned {
                address: 0x5006,
                alignment: 4,
            }),
        ),
        (0xffff_fffc, Err(Error::Overflow)),
    ] {
        let a = RegisterAnalysis::<Sh2>::analyze_with_inputs(
            &code,
            0x1000,
            &[Vbr, r2, r3],
            &[(Vbr, 0x4000), (r3, base)],
        )
        .unwrap();
        assert_eq!(a.after(0, &r2).unwrap().constant, Some(0x4000));
        assert_eq!(vector(&a, 2), expected);
    }
}
