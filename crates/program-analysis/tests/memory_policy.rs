use program_analysis::{
    ByteSpan, RegisterAnalysis,
    alignment::{Access, Error},
    memory::{Policy, Reason, Violation},
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Conditional,
};

fn span(start: u32, len: u32) -> ByteSpan {
    ByteSpan::new(start, len).unwrap()
}

#[test]
fn one_declared_object_must_cover_the_entire_operand() {
    let pieces = [span(0x100, 2), span(0x102, 2)];
    let policy = Policy {
        readable: &[span(0x100, 4)],
        writable: &pieces,
        protected: &[],
    };
    let both = span(0x101, 2);
    policy
        .check(Access {
            kind: Read,
            bytes: both,
        })
        .unwrap();
    for bytes in pieces {
        policy.check(Access { kind: Write, bytes }).unwrap();
    }
    assert!(matches!(
        policy.check(Access {
            kind: Write,
            bytes: both
        }),
        Err(Reason::Outside { .. })
    ));
    assert!(matches!(
        policy.check(Access {
            kind: Read,
            bytes: span(0x103, 2)
        }),
        Err(Reason::Outside { .. })
    ));
    for kind in [Read, Write] {
        assert!(matches!(
            Policy::default().check(Access { kind, bytes: both }),
            Err(Reason::Outside { .. })
        ));
    }
}

#[test]
fn a_partial_overlap_blocks_only_the_accessed_psx_lanes() {
    use psx_r3000a::{Instruction::*, PsxR3000A as Cpu, Register as R};
    let build = |op| RegisterAnalysis::<Cpu>::analyze(&[(8, op)], 8, &[]).unwrap();
    let policy = Policy {
        readable: &[],
        writable: &[span(0x1000, 4)],
        protected: &[span(0x1002, 1)],
    };
    build(Swl {
        rt: R::T0,
        base: R::ZERO,
        offset: 0x1001,
    })
    .verify_memory(&policy)
    .unwrap();
    let write = build(Swr {
        rt: R::T0,
        base: R::ZERO,
        offset: 0x1001,
    });
    assert!(matches!(
        write.verify_memory(&policy),
        Err(Violation::Operand {
            reason: Reason::Protected {
                address: 0x1002,
                ..
            },
            ..
        })
    ));
    let read = build(Lw {
        rt: R::T0,
        base: R::ZERO,
        offset: 1,
    });
    assert!(matches!(
        read.verify_memory(&policy),
        Err(Violation::Operand {
            reason: Reason::Address(Error::Misaligned { .. }),
            ..
        })
    ));
}

#[test]
fn mapped_pointer_reads_cannot_authorize_an_unresolved_access() {
    use rp2a03::{Rp2A03 as Cpu, decode_bytes};
    let nop = decode_bytes(&[0xea]).unwrap();
    let store = decode_bytes(&[0x91, 0xff]).unwrap();
    let code = [(0x8201, store), (0x2000, nop), (0x8200, nop)];
    let a = RegisterAnalysis::<Cpu>::analyze(&code, 0x8200, &[]).unwrap();
    let all = [ByteSpan::ALL];
    let p = Policy {
        readable: &all,
        writable: &all,
        protected: &[],
    };
    // Graph index 1 is input 0. The pointer fetch is split.
    assert_eq!(
        a.verify_memory(&p),
        Err(Violation::Operand {
            input: 0,
            operand: 2,
            kind: Write,
            reason: Reason::Address(Error::Unresolved)
        })
    );
}

#[test]
fn both_halves_of_a_wrapped_sfc_store_are_checked() {
    use w65c816::{AnalysisPoint, CodeLocation, CpuMode, W65C816M16X8, decode_bytes};
    let mode = CpuMode::NATIVE_M16_X8;
    let pc = CodeLocation::new(0x90, 0x1000);
    let op = decode_bytes(&[0x8f, 0xff, 0xff, 0xff], mode.widths())
        .unwrap()
        .instruction;
    let a =
        RegisterAnalysis::<W65C816M16X8>::analyze(&[(pc, op)], AnalysisPoint::new(pc, mode), &[])
            .unwrap();
    let mut p = Policy {
        readable: &[],
        writable: &[span(0xffffff, 1), span(0, 1)],
        protected: &[],
    };
    a.verify_memory(&p).unwrap();
    let deny = [span(0, 3)];
    p.protected = &deny;
    assert!(matches!(
        a.verify_memory(&p),
        Err(Violation::Operand {
            input: 0,
            operand: 1,
            kind: Write,
            reason: Reason::Protected { address: 0, .. }
        })
    ));
}

#[test]
fn sm83_stack_uses_predecrement_and_preserves_conditionality() {
    use sm83::{
        Condition::Z, Instruction::*, Location::StackPointer, Register16::Sp, Sm83,
        StackRegister::Bc,
    };
    let a = RegisterAnalysis::<Sm83>::analyze(
        &[
            (0, Load16Immediate(Sp, 1)),
            (3, Push(Bc)),
            (4, Pop(Bc)),
            (5, CallIf(Z, 0x2000)),
        ],
        0,
        &[StackPointer],
    )
    .unwrap();
    let seen = |i| {
        a.memory_operands(i)
            .unwrap()
            .iter()
            .map(|op| (op.source.kind, op.bytes.unwrap().first()))
            .collect::<Vec<_>>()
    };
    assert_eq!(seen(1), [(Write, 0), (Write, 0xffff)]);
    assert_eq!(seen(2), [(Read, 0xffff), (Read, 0)]);
    assert_eq!(seen(3), [(Write, 0), (Write, 0xffff)]);
    for i in [1, 2, 3] {
        let via_registers = a
            .memory_accesses(i)
            .unwrap()
            .map(|a| (a.kind, a.location))
            .collect::<Vec<_>>();
        assert_eq!(
            via_registers,
            seen(i)
                .into_iter()
                .map(|(kind, n)| (kind, sm83::MemoryAddress::Direct(n as u16)))
                .collect::<Vec<_>>()
        );
    }
    assert!(
        a.memory_operands(3)
            .unwrap()
            .iter()
            .all(|op| op.source.occurrence == Conditional)
    );
    let f = RegisterAnalysis::<Sm83>::analyze_with_inputs(
        &[(0, CallIf(Z, 0x400))],
        0,
        &[StackPointer],
        &[(StackPointer, 0x200)],
    )
    .unwrap();
    let p = Policy {
        readable: &[],
        writable: &[span(0x1ff, 1)],
        protected: &[],
    };
    assert!(matches!(
        f.verify_memory(&p),
        Err(Violation::Operand {
            operand: 1,
            reason: Reason::Outside { .. },
            ..
        })
    ));
}

#[test]
fn agreeing_indices_authorize_a_store_but_an_alternative_address_does_not() {
    use rp2a03::{Location::Register, RegisterLocation::X, Rp2A03, decode_bytes};
    let policy = Policy {
        writable: &[span(0xff, 1)],
        ..Policy::default()
    };
    let check = |on_fallthrough| {
        let op = |bytes: &[u8]| decode_bytes(bytes).unwrap();
        let code = [
            (0x8000, op(&[0xa2, 1])),              // LDX #1
            (0x8002, op(&[0x90, 2])),              // BCC join
            (0x8004, op(&[0xa2, on_fallthrough])), // LDX #...
            (0x8006, op(&[0x95, 0xfe])),           // join: STA $fe,X
        ];
        RegisterAnalysis::<Rp2A03>::analyze(&code, 0x8000, &[Register(X)])
            .unwrap()
            .verify_memory(&policy)
    };
    check(1).unwrap();
    // Zero-page indexing wraps $fe + 2 to $00. The joined X is not
    // constant, but the out-of-policy byte is now independently knowable.
    assert_eq!(
        check(2),
        Err(Violation::Operand {
            input: 3,
            operand: 0,
            kind: Write,
            reason: Reason::Outside { bytes: span(0, 1) }
        })
    );
}

#[test]
fn a_readable_region_can_still_forbid_the_write_half_of_an_increment() {
    use rp2a03::{Rp2A03, decode_bytes};
    let code = [(0x8100, decode_bytes(&[0xe6, 0x80]).unwrap())];
    let f = RegisterAnalysis::<Rp2A03>::analyze(&code, 0x8100, &[]).unwrap();
    let page_zero = span(0, 256);
    let p = Policy {
        readable: &[page_zero],
        writable: &[page_zero],
        protected: &[span(0x80, 1)],
    };
    assert!(matches!(
        f.verify_memory(&p),
        Err(Violation::Operand {
            operand: 1,
            kind: Write,
            reason: Reason::Protected { address: 0x80, .. },
            ..
        })
    ));
}

#[test]
fn a_merge_on_only_one_incoming_edge_cannot_certify_a_known_store_base() {
    use program_analysis::{Definition, verify_ready_paths};
    use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A as Cpu, Register as R};
    use typed_isa_core::{PathAction, PathError};

    // The taken edge reaches LWR with the entry value. The fallthrough
    // edge must forward the result of LWL to the very same instruction.
    let mut code = [
        (
            0,
            I::Bne {
                rs: R::A1,
                rt: R::ZERO,
                target: 12,
            },
        ),
        (4, I::nop()),
        (
            8,
            I::Lwl {
                rt: R::T0,
                base: R::ZERO,
                offset: 4,
            },
        ),
        (
            12,
            I::Lwr {
                rt: R::T0,
                base: R::ZERO,
                offset: 1,
            },
        ),
        (
            16,
            I::Sb {
                rt: R::T1,
                base: R::T0,
                offset: 0,
            },
        ),
        (20, I::Jr { rs: R::RA }),
        (24, I::nop()),
    ];
    let t = Gpr(R::T0);
    let a = RegisterAnalysis::<Cpu>::analyze_with_inputs(&code, 0, &[t], &[(t, 0x1000)]).unwrap();
    let graph_index = |input| {
        (0..code.len())
            .find(|&i| a.graph().input_index(i) == Some(input))
            .unwrap()
    };
    let before = a.before(graph_index(3), &t).unwrap();
    assert_eq!(
        before.definitions,
        [Definition::Entry, Definition::Write(graph_index(2))].into()
    );
    assert_eq!(before.constant, None);
    let policy = Policy {
        readable: &[span(1, 4)],
        writable: &[span(0x1000, 1)],
        protected: &[],
    };
    assert!(matches!(
        a.verify_memory(&policy),
        Err(Violation::Operand {
            input: 4,
            reason: Reason::Address(Error::Unresolved),
            ..
        })
    ));

    // Remove the early use. Strict readiness still requires both
    // incoming paths to agree about the pending register at the join.
    code[4].1 = I::nop();
    let result = verify_ready_paths::<Cpu, _, _>(&code, 0, (), |step, _| {
        Ok::<_, ()>(if step.successors.is_empty() {
            PathAction::Exit
        } else {
            PathAction::Continue
        })
    });
    assert!(matches!(result, Err(PathError::Conflict(3))));
}

#[test]
fn sm83_address_inputs_have_the_same_width_in_graph_and_path_checks() {
    use program_analysis::{AnalysisError, ValuePathError, verify_value_paths_with_inputs};
    use sm83::{
        ByteRegister::{H, L},
        IndirectAddress::HlIncrement,
        Instruction::*,
        Location::{Register, StackPointer},
        Sm83,
    };
    use typed_isa_core::PathAction;

    let code = [(0, LoadIndirectFromA(HlIncrement)), (1, Return)];
    let regs = [Register(H), Register(L), StackPointer];
    let analyze =
        |inputs: &[_]| RegisterAnalysis::<Sm83>::analyze_with_inputs(&code, 0, &regs, inputs);
    let check = |inputs: &[_]| {
        verify_value_paths_with_inputs::<Sm83, _, _>(
            &code,
            0,
            &regs,
            inputs,
            (),
            |step, _, before, after| {
                if step.index == 0 {
                    for reg in &regs[..2] {
                        assert_eq!(before.get(reg).constant(), Some(255));
                        assert_eq!(after.get(reg).constant(), Some(0));
                    }
                    Ok::<_, ()>(PathAction::Continue)
                } else {
                    Ok(PathAction::Exit)
                }
            },
        )
    };
    let inputs = [(regs[0], 255), (regs[1], 255), (StackPointer, 65535)];
    let a = analyze(&inputs).unwrap();
    check(&inputs).unwrap();
    assert_eq!(a.memory_operands(0).unwrap()[0].bytes, Ok(span(65535, 1)));
    let ret = a.memory_operands(1).unwrap();
    assert_eq!(
        (ret[0].bytes, ret[1].bytes),
        (Ok(span(65535, 1)), Ok(span(0, 1)))
    );
    for invalid in [(regs[1], 256), (StackPointer, 65536), inputs[0]] {
        let bad = [inputs[0], invalid];
        assert!(matches!(analyze(&bad), Err(AnalysisError::Input(1))));
        assert!(matches!(check(&bad), Err(ValuePathError::Input(1))));
    }
}
