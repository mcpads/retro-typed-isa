//! SH-4 Software Manual §§2.5, 5 and 9. Exercise the register bank and
//! transfer width at each instruction as well as the whole-graph policy.
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use sh4::{
    AnalysisPoint, FloatBank, GeneralRegisterBank as Bank, Instruction as I, Location as L,
    Register as R, Sh4Pr0Sz0 as Cpu, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence, TypedIsa,
};

fn point(bank: Bank) -> AnalysisPoint {
    AnalysisPoint::for_profile::<Cpu>(0x8000, bank, FloatBank::Primary)
}
fn span(first: u32, width: u32) -> ByteSpan {
    ByteSpan::new(first, width).unwrap()
}
fn analyze(ops: &[I], inputs: &[(R, u32)], bank: Bank) -> RegisterAnalysis<Cpu> {
    let entry = point(bank);
    let code = ops
        .iter()
        .enumerate()
        .map(|(i, &op)| (entry.location + 2 * i as u32, op))
        .collect::<Vec<_>>();
    let inputs = inputs
        .iter()
        .map(|&(r, v)| (L::General(entry.general_register(r)), v))
        .collect::<Vec<_>>();
    let regs = inputs.iter().map(|&(r, _)| r).collect::<Vec<_>>();
    RegisterAnalysis::analyze_with_inputs(&code, entry, &regs, &inputs).unwrap()
}

#[test]
fn successive_pushes_reach_the_last_protected_byte_and_pops_restore_sp() {
    let push = I::MovLStorePreDec {
        rm: R::R3,
        rn: R::R15,
    };
    let pop = I::MovLLoadPostInc {
        rm: R::R15,
        rn: R::R3,
    };
    let a = analyze(&[push, push, pop, pop], &[(R::R15, 0x1008)], Bank::Primary);
    let sp = L::General(point(Bank::Primary).general_register(R::R15));
    for (i, (kind, addr, out)) in [
        (Write, 0x1004, 0x1004),
        (Write, 0x1000, 0x1000),
        (Read, 0x1000, 0x1004),
        (Read, 0x1004, 0x1008),
    ]
    .into_iter()
    .enumerate()
    {
        let ops = a.memory_operands(i).unwrap();
        assert_eq!(ops.len(), 1);
        assert_eq!(ops[0].source.kind, kind);
        assert_eq!(ops[0].bytes, Ok(span(addr, 4)));
        assert_eq!(a.after(i, &sp).unwrap().constant, Some(out));
    }
    let policy = Policy {
        readable: &[span(0x1000, 8)],
        writable: &[span(0x1000, 8)],
        protected: &[],
    };
    a.verify_memory(&policy).unwrap();
    assert!(matches!(
        a.verify_memory(&Policy {
            protected: &[span(0x1003, 1)],
            ..policy
        }),
        Err(Violation::Operand {
            input: 1,
            kind: Write,
            reason: Reason::Protected {
                address: 0x1003,
                ..
            },
            ..
        })
    ));
}

#[test]
fn shared_mac_consumes_two_words_and_a_split_mac_keeps_the_missing_side() {
    let mac = I::MacL {
        rm: R::R2,
        rn: R::R2,
    };
    let reg = L::General(point(Bank::Primary).general_register(R::R2));
    let a = analyze(&[mac], &[(R::R2, 8)], Bank::Primary);
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].bytes, Ok(span(8, 4)));
    assert_eq!(ops[1].bytes, Ok(span(12, 4)));
    assert_eq!(a.after(0, &reg).unwrap().constant, Some(16));
    let a = analyze(&[mac], &[(R::R2, 0xffff_fffc)], Bank::Primary);
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops[0].bytes, Ok(span(0xffff_fffc, 4)));
    assert_eq!(ops[1].bytes, Err(Error::Overflow));
    let a = analyze(
        &[I::MacW {
            rm: R::R2,
            rn: R::R6,
        }],
        &[(R::R2, 2)],
        Bank::Primary,
    );
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 2);
    assert!(ops.iter().any(|o| o.bytes == Ok(span(2, 2))));
    assert!(ops.iter().any(|o| o.bytes == Err(Error::Unresolved)));
    assert_eq!(a.after(0, &reg).unwrap().constant, Some(4));
}

#[test]
fn banked_r0_and_gbr_select_the_byte_and_unknown_banks_stay_unknown() {
    let at = point(Bank::Banked);
    let r0 = L::General(at.general_register(R::R0));
    let other = L::General(point(Bank::Primary).general_register(R::R0));
    let code = [(at.location, I::AndB { imm: 0x80 })];
    let a = RegisterAnalysis::<Cpu>::analyze_with_inputs(
        &code,
        at,
        &[r0, other, L::Gbr],
        &[(r0, 3), (other, 6), (L::Gbr, 0x1000)],
    )
    .unwrap();
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].source.kind, Read);
    assert_eq!(ops[1].source.kind, Write);
    assert!(ops.iter().all(|o| o.bytes == Ok(span(0x1003, 1))));
    let b = RegisterAnalysis::<Cpu>::analyze_with_inputs(
        &code,
        point(Bank::Unknown),
        &[r0, other, L::Gbr],
        &[(r0, 3), (other, 6), (L::Gbr, 0x1000)],
    )
    .unwrap();
    let unknown = b.memory_operands(0).unwrap();
    assert_eq!(unknown.len(), 2);
    assert!(unknown.iter().all(|o| o.bytes == Err(Error::Unresolved)));
}

#[test]
fn fmov_postincrement_uses_sz_at_the_site_and_preserves_the_alignment_error() {
    macro_rules! transfer {
        ($profile:ty,$base:expr) => {{
            let at =
                AnalysisPoint::for_profile::<$profile>(0x1000, Bank::Primary, FloatBank::Primary);
            let op = *<$profile>::decode_one(&0xf219_u16.to_le_bytes(), &at.location)
                .unwrap()
                .instruction();
            let reg = L::General(at.general_register(R::R1));
            let a = RegisterAnalysis::<$profile>::analyze_with_inputs(
                &[(at.location, op)],
                at,
                &[reg],
                &[(reg, $base)],
            )
            .unwrap();
            (
                a.memory_operands(0).unwrap()[0].bytes,
                a.after(0, &reg).unwrap().constant,
            )
        }};
    }
    assert_eq!(transfer!(Cpu, 8), (Ok(span(8, 4)), Some(12)));
    assert_eq!(transfer!(Sh4Pr1Sz0, 8), (Ok(span(8, 4)), Some(12)));
    assert_eq!(transfer!(Sh4Pr0Sz1, 8), (Ok(span(8, 8)), Some(16)));
    assert_eq!(
        transfer!(Sh4Pr0Sz1, 4).0,
        Err(Error::Misaligned {
            address: 4,
            alignment: 8
        })
    );
}

#[test]
fn slot_writes_keep_their_input_index_and_cache_effects_cannot_be_authorized() {
    let at = point(Bank::Primary);
    let sp = L::General(at.general_register(R::R15));
    let code = [
        (
            at.location + 2,
            I::MovLStorePreDec {
                rm: R::R2,
                rn: R::R15,
            },
        ),
        (at.location, I::Rts),
    ];
    let a =
        RegisterAnalysis::<Cpu>::analyze_with_inputs(&code, at, &[sp], &[(sp, 0x4000)]).unwrap();
    assert!(a.memory_operands(0).unwrap().is_empty());
    assert_eq!(a.memory_operands(2), None);
    assert!(matches!(
        a.verify_memory(&Policy::default()),
        Err(Violation::Operand {
            input: 0,
            kind: Write,
            reason: Reason::Outside { bytes },
            ..
        }) if bytes == span(0x3ffc, 4)
    ));
    let all = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    };
    for op in [
        I::Pref { rn: R::R8 },
        I::Ocbp { rn: R::R8 },
        I::Ocbwb { rn: R::R8 },
        I::Ocbi { rn: R::R8 },
        I::MovcaL { rn: R::R8 },
        I::Tas { rn: R::R8 },
    ] {
        let a = analyze(&[op], &[(R::R8, 0x1000)], Bank::Primary);
        assert!(matches!(
            a.verify_memory(&all),
            Err(Violation::Operand {
                reason: Reason::Address(Error::Unsupported),
                ..
            })
        ));
        if matches!(op, I::Pref { .. }) {
            let ops = a.memory_operands(0).unwrap();
            // R8 alone does not resolve the fill, displaced line or SQ.
            let external: Vec<_> = ops
                .iter()
                .filter(|o| matches!(o.source.location, L::Memory(_)))
                .collect();
            assert_eq!(external.len(), 3);
            assert_eq!(
                external.iter().filter(|o| o.source.kind == Write).count(),
                2
            );
            assert!(
                external
                    .iter()
                    .all(|o| o.source.occurrence == AccessOccurrence::Conditional
                        && o.bytes == Err(Error::Unsupported))
            );
        }
    }
}

// SH-4 Software Manual, FMOV / FMOV.S format tables. Bit zero of a
// paired floating-register selector can choose XD. It must never alter
// the GPR that supplies the address or the bank that supplies R0.
#[test]
fn fmov_memory_formats_cover_all_selectors_in_each_pr_sz_profile() {
    fn check<P>(width: u32)
    where
        P: sh4::Sh4Profile<CodeLocation = u32>
            + program_analysis::memory::MemoryProfile<AnalysisPoint = AnalysisPoint, Location = L>,
    {
        for bank in [Bank::Primary, Bank::Banked] {
            let at = AnalysisPoint::for_profile::<P>(0x8000, bank, FloatBank::Alternate);
            let reg = |r: u16| L::General(at.general_register(R::new(r as u8).unwrap()));
            let value = |r: u16| 0x100 + 0x10 * u32::from(r);
            for pair in 0..=255u16 {
                for selector in 6..=11 {
                    let word = 0xf000 | (pair << 4) | selector;
                    let load = matches!(selector, 6 | 8 | 9);
                    let base = if load { pair & 15 } else { pair >> 4 };
                    let input = value(base);
                    let start = match selector {
                        6 | 7 => input + value(0),
                        11 => input - width,
                        _ => input,
                    };
                    let after = match selector {
                        9 => input + width,
                        11 => input - width,
                        _ => input,
                    };
                    let op = *P::decode_one(&word.to_le_bytes(), &at.location)
                        .unwrap()
                        .instruction();
                    let mut inputs = vec![(reg(base), input)];
                    if base != 0 {
                        inputs.push((reg(0), value(0)));
                    }
                    let regs = inputs.iter().map(|&(l, _)| l).collect::<Vec<_>>();
                    let facts = RegisterAnalysis::<P>::analyze_with_inputs(
                        &[(at.location, op)],
                        at,
                        &regs,
                        &inputs,
                    )
                    .unwrap();
                    let ops = facts.memory_operands(0).unwrap();
                    assert_eq!(ops.len(), 1, "{word:04x}");
                    assert_eq!(ops[0].bytes, Ok(span(start, width)), "{word:04x}");
                    assert_eq!(
                        ops[0].source.kind,
                        if load { Read } else { Write },
                        "{word:04x}"
                    );
                    assert_eq!(
                        facts.after(0, &reg(base)).unwrap().constant,
                        Some(after),
                        "{word:04x}"
                    );
                }
            }
        }
    }
    check::<Cpu>(4);
    check::<Sh4Pr0Sz1>(8);
    check::<Sh4Pr1Sz0>(4);
    // A pair decoded in the supported SZ=1 state must not be reusable
    // in the reserved PR=SZ=1 state. Ordinary integer transfers still work.
    let at = AnalysisPoint::for_profile::<Sh4Pr1Sz1>(0x8000, Bank::Primary, FloatBank::Primary);
    let reg = L::General(at.general_register(R::R1));
    let analyze = |op| {
        RegisterAnalysis::<Sh4Pr1Sz1>::analyze_with_inputs(
            &[(at.location, op)],
            at,
            &[reg],
            &[(reg, 8)],
        )
    };
    for pair in 0..=255u16 {
        for selector in 6..=11 {
            let bytes = (0xf000 | (pair << 4) | selector).to_le_bytes();
            let pair_op = *Sh4Pr0Sz1::decode_one(&bytes, &at.location)
                .unwrap()
                .instruction();
            assert!(analyze(pair_op).is_err());
        }
    }
    let integer = analyze(I::MovLLoadPostInc {
        rm: R::R1,
        rn: R::R2,
    })
    .unwrap();
    assert_eq!(integer.memory_operands(0).unwrap()[0].bytes, Ok(span(8, 4)));
}

// §9.99. The byte at the end of the line is allowed. A dirty hit may
// write the protected first byte of the line back before the locked pair.
#[test]
fn the_locked_pair_does_not_bound_a_tas_purge() {
    let address = 0x8c00_001f;
    let byte = span(address, 1);
    let a = analyze(&[I::Tas { rn: R::R4 }], &[(R::R4, address)], Bank::Primary);
    assert!(matches!(
        a.verify_memory(&Policy {
            readable: &[byte],
            writable: &[byte],
            protected: &[span(0x8c00_0000, 1)]
        }),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Unsupported),
            ..
        })
    ));
    let ops = a.memory_operands(0).unwrap();
    for kind in [Read, Write] {
        assert_eq!(
            ops.iter()
                .filter(|o| o.source.kind == kind
                    && o.bytes == Ok(byte)
                    && o.source.occurrence == AccessOccurrence::Always)
                .count(),
            1
        );
    }
}
