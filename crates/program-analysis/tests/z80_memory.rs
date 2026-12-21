//! Zilog Z80 CPU User Manual UM008011-0816. Use the architectural
//! 16-bit memory space, independent of ports and cartridge mapping.
use program_analysis::{
    AnalysisError, ByteSpan, RegisterAnalysis,
    alignment::Error,
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
};
use z80::{
    ByteRegister::*,
    Condition,
    IndexRegister::{Ix, Iy},
    Instruction as I,
    Location::{self as L, ByteRegister as Reg, StackPointer as Sp},
    Register16, Z80,
};

fn span(n: u32, width: u32) -> ByteSpan {
    ByteSpan::new(n, width).unwrap()
}
fn facts(ops: &[I], input: &[(L, u32)]) -> RegisterAnalysis<Z80> {
    let mut pc = 0x4000;
    let mut code = Vec::new();
    for op in ops {
        code.push((pc, *op));
        pc += z80::encode_bytes(op).unwrap().len() as u16;
    }
    let regs = [
        Sp,
        Reg(B),
        Reg(C),
        Reg(D),
        Reg(E),
        Reg(H),
        Reg(L),
        Reg(IxHigh),
        Reg(IxLow),
        Reg(IyHigh),
        Reg(IyLow),
    ];
    RegisterAnalysis::analyze_with_inputs(&code, 0x4000, &regs, input).unwrap()
}

#[test]
fn conditional_stack_transfers_split_at_wrap_and_exchange_uses_the_old_sp() {
    let a = facts(&[I::CallCond(Condition::Nz, 0x9000)], &[(Sp, 1)]);
    let ops = a.memory_operands(0).unwrap();
    assert_eq!(ops.len(), 2);
    for (op, addr) in ops.iter().zip([0xffff, 0]) {
        assert_eq!(op.bytes, Ok(span(addr, 1)));
        assert_eq!(op.source.kind, Write);
        assert_eq!(op.source.occurrence, Conditional);
    }
    let policy = Policy {
        writable: &[ByteSpan::ALL],
        protected: &[span(0, 1)],
        ..Policy::default()
    };
    assert!(matches!(
        a.verify_memory(&policy),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            reason: Reason::Protected { address: 0, .. },
            ..
        })
    ));
    let a = facts(
        &[
            I::PushIx(Ix),
            I::ExSpIx(Iy),
            I::PopIx(Ix),
            I::RetCond(Condition::Z),
        ],
        &[(Sp, 0x8000)],
    );
    assert_eq!(a.memory_operands(0).unwrap()[0].bytes, Ok(span(0x7ffe, 2)));
    let swap = a.memory_operands(1).unwrap();
    assert_eq!(swap.len(), 2);
    assert_eq!((swap[0].source.kind, swap[1].source.kind), (Read, Write));
    assert!(swap.iter().all(|op| op.bytes == Ok(span(0x7ffe, 2))));
    assert_eq!(a.memory_operands(2).unwrap()[0].bytes, Ok(span(0x7ffe, 2)));
    let ret = a.memory_operands(3).unwrap()[0];
    assert_eq!(ret.source.occurrence, Conditional);
    assert_eq!(ret.bytes, Ok(span(0x8000, 2)));
}

#[test]
fn both_index_prefixes_use_signed_displacements_and_actual_register_halves() {
    for (ix, hi, lo) in [(Ix, IxHigh, IxLow), (Iy, IyHigh, IyLow)] {
        for d in i8::MIN..=i8::MAX {
            let a = facts(&[I::LdIxImm(ix, 1), I::IncIxDisp(ix, d)], &[]);
            let actual = a.memory_operands(1).unwrap();
            assert_eq!(actual.len(), 2);
            let ea = (1 + i32::from(d)).rem_euclid(65536) as u32;
            assert!(actual.iter().all(|op| op.bytes == Ok(span(ea, 1))));
            assert_eq!(
                (actual[0].source.kind, actual[1].source.kind),
                (Read, Write)
            );
        }
        let a = facts(
            &[
                I::IncIx(ix),
                I::LdSpIx(ix),
                I::AddIxRR(ix, Register16::Hl),
                I::DecIx(ix),
                I::LdIxDispImm(ix, 1, 42),
            ],
            &[(Reg(hi), 0xff), (Reg(lo), 0xff)],
        );
        assert_eq!(a.after(1, &Sp).unwrap().constant, Some(0));
        assert_eq!(a.memory_operands(4).unwrap()[0].bytes, Ok(span(0, 1)));
        let missing = facts(&[I::LdIxDispImm(ix, -1, 0)], &[(Reg(hi), 0)]);
        assert_eq!(
            missing.memory_operands(0).unwrap()[0].bytes,
            Err(Error::Unresolved)
        );
    }
}

#[test]
fn single_step_blocks_update_each_pair_independently() {
    let a = facts(
        &[I::Ldi, I::Ldd, I::Cpi, I::Cpd],
        &[
            (Reg(H), 255),
            (Reg(L), 255),
            (Reg(D), 127),
            (Reg(E), 255),
            (Reg(B), 0),
            (Reg(C), 1),
        ],
    );
    for (i, src, dst) in [(0, 0xffff, 0x7fff), (1, 0, 0x8000)] {
        let ops = a.memory_operands(i).unwrap();
        assert_eq!(ops.len(), 2);
        assert_eq!((ops[0].source.kind, ops[0].bytes), (Read, Ok(span(src, 1))));
        assert_eq!(
            (ops[1].source.kind, ops[1].bytes),
            (Write, Ok(span(dst, 1)))
        );
    }
    assert_eq!(a.pair_before(1, Register16::Bc), Some(0));
    assert_eq!(a.pair_before(2, Register16::Bc), Some(0xffff));
    assert_eq!(a.pair_before(3, Register16::De), Some(0x7fff));
    assert_eq!(a.pair_before(3, Register16::Hl), Some(0));
    let partial = facts(&[I::Ldi, I::Cpi], &[(Reg(H), 0x31), (Reg(L), 1)]);
    assert_eq!(
        partial.memory_operands(0).unwrap()[1].bytes,
        Err(Error::Unresolved)
    );
    assert_eq!(
        partial.memory_operands(1).unwrap()[0].bytes,
        Ok(span(0x3102, 1))
    );
}

#[test]
fn wrapping_words_ports_and_repeating_blocks_have_separate_policies() {
    let a = facts(&[I::LdAddrHL(0xffff)], &[]);
    let ops = a.memory_operands(0).unwrap();
    assert!(std::ptr::eq(ops[0].source, ops[1].source));
    assert_eq!(ops[0].source.occurrence, Always);
    assert_eq!(ops[0].bytes, Ok(span(0xffff, 1)));
    assert_eq!(ops[1].bytes, Ok(span(0, 1)));
    a.verify_memory(&Policy {
        writable: &[span(0, 1), span(0xffff, 1)],
        ..Policy::default()
    })
    .unwrap();
    let all = Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    };
    for op in [
        I::OutPortA(1),
        I::Ini,
        I::Outd,
        I::Ldir,
        I::Lddr,
        I::Cpir,
        I::Cpdr,
        I::Inir,
        I::Indr,
        I::Otir,
        I::Otdr,
    ] {
        let a = facts(&[op], &[(Reg(H), 1), (Reg(L), 0), (Reg(D), 2), (Reg(E), 0)]);
        let ops = a.memory_operands(0).unwrap();
        if matches!(op, I::Ini | I::Outd) {
            assert_eq!(ops.len(), 2);
            assert!(ops.iter().any(|o| o.bytes == Ok(span(0x100, 1))));
        } else {
            assert!(ops.iter().all(|o| o.bytes == Err(Error::Unsupported)));
        }
        assert!(matches!(
            a.verify_memory(&all),
            Err(Violation::Operand {
                reason: Reason::Address(Error::Unsupported),
                ..
            })
        ));
    }
    for (loc, v) in [
        (Reg(IxLow), 256),
        (Sp, 0x1_0000),
        (L::Flag(z80::Flag::Carry), 1),
    ] {
        assert!(matches!(
            RegisterAnalysis::<Z80>::analyze_with_inputs(&[(0, I::Nop)], 0, &[loc], &[(loc, v)]),
            Err(AnalysisError::Input(0))
        ));
    }
}

#[test]
fn documented_selector_pages_keep_every_memory_and_port_source() {
    let regs = [
        Sp,
        Reg(B),
        Reg(C),
        Reg(D),
        Reg(E),
        Reg(H),
        Reg(L),
        Reg(IxHigh),
        Reg(IxLow),
        Reg(IyHigh),
        Reg(IyLow),
    ];
    let seeds = regs.map(|reg| (reg, 0x10));
    for prefix in [
        &[][..],
        &[0xcb],
        &[0xed],
        &[0xdd],
        &[0xfd],
        &[0xdd, 0xcb, 0],
        &[0xfd, 0xcb, 0],
    ] {
        let mut checked = 0;
        for selector in 0..=255 {
            let mut raw = [0; 6];
            raw[..prefix.len()].copy_from_slice(prefix);
            raw[prefix.len()] = selector;
            let Ok(decoded) = z80::decode_bytes(&raw) else {
                continue;
            };
            let ins = decoded.into_instruction();
            let a = facts(&[ins], &seeds);
            let expected = a.graph().facts().instructions()[0]
                .semantics
                .location_accesses
                .iter()
                .filter(|v| matches!(v.location, L::Memory { .. } | L::Port(_)));
            let parts = a.memory_operands(0).unwrap();
            // All seeded addresses in this matrix fit without splitting.
            assert_eq!(parts.len(), expected.clone().count(), "{ins:?}");
            for (op, source) in parts.iter().zip(expected) {
                assert!(std::ptr::eq(source, op.source));
                if let L::Memory { byte_len, .. } = source.location
                    && !matches!(
                        ins,
                        I::Ldir
                            | I::Lddr
                            | I::Cpir
                            | I::Cpdr
                            | I::Inir
                            | I::Indr
                            | I::Otir
                            | I::Otdr
                    )
                {
                    let n = op.bytes.unwrap_or_else(|e| panic!("{ins:?} {e:?}"));
                    assert_eq!(n.last() - n.first() + 1, u32::from(byte_len));
                } else {
                    assert_eq!(op.bytes, Err(Error::Unsupported));
                }
            }
            checked += 1;
        }
        assert!(checked > 0);
    }
}
