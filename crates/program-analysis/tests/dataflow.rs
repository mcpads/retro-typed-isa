use program_analysis::{AnalysisError, Definition::*, RegisterAnalysis, pending_load};
use psx_r3000a::{Instruction as P, Location::Gpr, PsxR3000A, Register as R};
use sh2::{Instruction as H, Location as L, Register as G, Sh2};
use std::collections::BTreeSet;
use typed_isa_core::FlowError;

#[test]
fn psx_link_replaces_the_incoming_ra_before_the_slot_on_both_paths() {
    let ra = Gpr(R::RA);
    for word in [0x0510_0002, 0x0511_0002] {
        let code = [
            (0, psx_r3000a::decode_word(word, 0).unwrap()),
            (
                4,
                P::Addu {
                    rd: R::T1,
                    rs: R::RA,
                    rt: R::ZERO,
                },
            ),
            (8, P::nop()),
            (12, P::nop()),
        ];
        let f = RegisterAnalysis::<PsxR3000A>::analyze_with_inputs(
            &code,
            0,
            &[ra, Gpr(R::ZERO), Gpr(R::T0), Gpr(R::T1)],
            // The same zero input takes BGEZAL and falls through BLTZAL.
            &[(ra, 0x4444), (Gpr(R::T0), 0)],
        )
        .unwrap();
        assert_eq!(f.before(0, &ra).unwrap().constant, Some(0x4444));
        assert_eq!(f.uses(Write(0), &ra), Some(vec![1]));
        let value = f.before(1, &ra).unwrap();
        assert_eq!(value.constant, Some(8));
        assert_eq!(value.definitions, BTreeSet::from([Write(0)]));
        assert!(f.graph().opaque_exits().eq([1]));
        assert_eq!(f.after(1, &Gpr(R::T1)).unwrap().constant, Some(8));
    }
}

#[test]
fn a_slot_feeds_both_destinations_but_independent_arrivals_are_rejected() {
    let r = L::Register(G::R1);
    let code = [
        (0x100, H::Bts { disp: 1 }),
        (0x102, H::MovImm { rn: G::R1, imm: -1 }),
        (0x104, H::Nop),
        (0x106, H::Nop),
    ];
    let flow = RegisterAnalysis::<Sh2>::analyze(&code, 0x100, &[r]).unwrap();
    assert_eq!(flow.graph().successors(0), Some(&[1][..]));
    assert_eq!(flow.graph().slot_owner(1), Some(0));
    assert_eq!(flow.graph().successors(1), Some(&[2, 3][..]));
    assert_eq!(flow.graph().predecessors(3), Some(&[1, 2][..]));
    assert_eq!(flow.graph().external_successors(3), Some(&[0x108][..]));
    for i in [2, 3] {
        assert_eq!(flow.before(i, &r).unwrap().constant, Some(u32::MAX))
    }
    let mut dual = code;
    dual[0].1 = H::Bts { disp: -1 };
    assert!(matches!(
        RegisterAnalysis::<Sh2>::analyze(&dual, 0x100, &[r]),
        Err(AnalysisError::Flow(FlowError::UnsafeSlot(1)))
    ));
    assert!(matches!(
        RegisterAnalysis::<Sh2>::analyze(&code[..1], 0x100, &[r]),
        Err(AnalysisError::Flow(FlowError::MissingSlot(0)))
    ));
    for slot in [
        H::Rts,
        H::MovLPcRel { disp: 2, rn: G::R1 },
        H::Mova { disp: 1 },
    ] {
        dual[1].1 = slot;
        assert!(matches!(
            RegisterAnalysis::<Sh2>::analyze(&dual, 0x100, &[r]),
            Err(AnalysisError::Flow(FlowError::UnsafeSlot(1)))
        ));
    }
}

#[test]
fn join_keeps_all_sources_but_only_a_shared_constant() {
    let r = L::Register(G::R2);
    for other in [7, 9] {
        let code = [
            (0x100, H::MovImm { rn: G::R2, imm: 7 }),
            (0x102, H::Bt { disp: 0 }),
            (
                0x104,
                H::MovImm {
                    rn: G::R2,
                    imm: other,
                },
            ),
            (
                0x106,
                H::MovReg {
                    rn: G::R3,
                    rm: G::R2,
                },
            ),
            (0x108, H::Nop),
        ];
        let a = RegisterAnalysis::<Sh2>::analyze(&code, 0x100, &[r, L::Register(G::R3)]).unwrap();
        let value = a.before(3, &r).unwrap();
        assert_eq!(value.constant, (other == 7).then_some(7));
        assert_eq!(value.definitions, BTreeSet::from([Write(0), Write(2)]));
        for writer in [0, 2] {
            assert_eq!(a.uses(Write(writer), &r).unwrap(), [3])
        }
        assert_eq!(
            a.before(4, &L::Register(G::R3)).unwrap().constant,
            value.constant
        );
    }
}

#[test]
fn links_reach_slots_but_do_not_invent_a_call_return_edge() {
    let code = [
        (8, H::Nop),
        (0, H::Bsr { disp: 2 }),
        (2, H::StsPr { rn: G::R3 }),
        (4, H::Nop),
    ];
    let a = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[L::Pr]).unwrap();
    assert_eq!(a.graph().input_index(0), Some(1));
    assert_eq!(a.graph().facts().instructions().len(), 2);
    assert_eq!(a.before(1, &L::Pr).unwrap().constant, Some(4));
    assert_eq!(a.uses(Write(0), &L::Pr).unwrap(), [1]);
    assert_eq!(a.graph().opaque_exits().collect::<Vec<_>>(), [1]);
}

#[test]
fn load_delay_reads_old_value_and_propagates_new_definition_afterward() {
    let t = Gpr(R::T0);
    let copy = |rd| P::Addu {
        rd,
        rs: R::T0,
        rt: R::ZERO,
    };
    for load in [
        P::Lw {
            rt: R::T0,
            base: R::SP,
            offset: 4,
        },
        P::Mfc2 { rt: R::T0, rd: 1 },
        P::Mfc0 { rt: R::T0, rd: 12 },
    ] {
        let mut code = [
            (
                0,
                P::Ori {
                    rt: R::T0,
                    rs: R::ZERO,
                    immediate: 9,
                },
            ),
            (4, load),
            (8, copy(R::T1)),
            (12, copy(R::T2)),
            (16, P::nop()),
        ];
        let a =
            RegisterAnalysis::<PsxR3000A>::analyze(&code, 0, &[t, Gpr(R::T1), Gpr(R::T2)]).unwrap();
        assert_eq!(a.pending(2).collect::<Vec<_>>(), [(1, &t)]);
        assert_eq!(a.after(1, &t), a.before(2, &t));
        assert_eq!(a.after(2, &t), a.before(3, &t));
        assert_eq!(a.before(2, &t).unwrap().constant, Some(9));
        assert_eq!(a.before(3, &Gpr(R::T1)).unwrap().constant, Some(9));
        assert_eq!(a.before(4, &Gpr(R::T2)).unwrap().constant, None);
        assert_eq!(a.uses(Write(0), &t).unwrap(), [2]);
        assert_eq!(a.uses(Write(1), &t).unwrap(), [3]);
        code[2].1 = copy(R::T0);
        assert!(matches!(
            RegisterAnalysis::<PsxR3000A>::analyze(&code, 0, &[]),
            Err(AnalysisError::PendingWrite(2))
        ));
    }
    assert_eq!(
        pending_load(&P::Lw {
            rt: R::ZERO,
            base: R::SP,
            offset: 4
        }),
        None
    );
}

#[test]
fn load_in_a_branch_slot_delays_across_the_transfer() {
    let t = Gpr(R::T0);
    let code = [
        (
            0,
            P::Lui {
                rt: R::T0,
                immediate: 0x8001,
            },
        ),
        (4, P::J { target: 0x100 }),
        (
            8,
            P::Lbu {
                rt: R::T0,
                base: R::SP,
                offset: 0,
            },
        ),
        (12, P::nop()),
        (
            0x100,
            P::Addiu {
                rt: R::T1,
                rs: R::T0,
                immediate: -1,
            },
        ),
        (0x104, P::nop()),
    ];
    let a = RegisterAnalysis::<PsxR3000A>::analyze(&code, 0, &[t, Gpr(R::T1)]).unwrap();
    assert_eq!(a.graph().input_index(3), Some(4));
    assert_eq!(a.before(4, &Gpr(R::T1)).unwrap().constant, Some(0x8000ffff));
    assert_eq!(
        a.before(4, &t).unwrap().definitions,
        BTreeSet::from([Write(2)])
    );
}

#[test]
fn loop_loses_a_changing_constant_and_keeps_both_definitions() {
    use w65c816::{
        AddressingMode as A, AnalysisPoint, CodeLocation, CpuMode, Instruction as I, Location,
        Mnemonic::*, Operand as O, RegisterLocation, W65C816M8X8, Width,
    };
    let pc = |offset| CodeLocation::new(1, offset);
    let entry = AnalysisPoint::new(pc(0), CpuMode::NATIVE_M8_X8);
    let x = Location::Register(RegisterLocation::X(Width::Eight));
    let code = [
        (pc(0), I::new(Ldx, A::Immediate, O::Byte(255))),
        (pc(2), I::new(Inx, A::Implied, O::None)),
        (pc(3), I::new(Bne, A::Relative8, O::Relative8(-3))),
    ];
    let a =
        RegisterAnalysis::<W65C816M8X8>::analyze(&code, entry, std::slice::from_ref(&x)).unwrap();
    assert_eq!(a.before(1, &x).unwrap().constant, None);
    assert_eq!(
        a.before(1, &x).unwrap().definitions,
        BTreeSet::from([Write(0), Write(1)])
    );
    let b = RegisterAnalysis::<W65C816M8X8>::analyze(&code[..2], entry, std::slice::from_ref(&x))
        .unwrap();
    assert_eq!(b.before(1, &x).unwrap().constant, Some(255));
}

#[test]
fn partial_register_write_retains_the_upper_byte_definition() {
    use v30::{
        AnalysisPoint, CodeLocation, Instruction::*, InterruptState, Location, Operand::*,
        Register8 as B, Register16 as W, V30,
    };
    let pc = |off| CodeLocation { seg: 2, off };
    let ax = Location::Register16(W::AX);
    let code = [
        (
            pc(0),
            Mov {
                dest: Reg16(W::AX),
                src: Imm16(123),
            },
        ),
        (
            pc(3),
            Mov {
                dest: Reg8(B::AL),
                src: Imm8(7),
            },
        ),
        (
            pc(5),
            Mov {
                dest: Reg16(W::BX),
                src: Reg16(W::AX),
            },
        ),
    ];
    let a = RegisterAnalysis::<V30>::analyze(
        &code,
        AnalysisPoint::new(pc(0), InterruptState::Enabled),
        std::slice::from_ref(&ax),
    )
    .unwrap();
    assert_eq!(a.before(2, &ax).unwrap().constant, Some(7));
    assert_eq!(
        a.before(2, &ax).unwrap().definitions,
        BTreeSet::from([Write(0), Write(1)])
    );
    assert_eq!(a.uses(Write(0), &ax).unwrap(), [2]);
}

#[test]
fn a_load_on_one_incoming_edge_settles_only_after_the_join_reads() {
    let t = Gpr(R::T0);
    let u = Gpr(R::T1);
    let code = [
        (
            0,
            P::Addiu {
                rt: R::T0,
                rs: R::ZERO,
                immediate: 9,
            },
        ),
        (
            4,
            P::Beq {
                rs: R::A0,
                rt: R::ZERO,
                target: 16,
            },
        ),
        (8, P::nop()),
        (
            12,
            P::Lh {
                rt: R::T0,
                base: R::SP,
                offset: 2,
            },
        ),
        (
            16,
            P::Ori {
                rt: R::T1,
                rs: R::T0,
                immediate: 0x80,
            },
        ),
        (
            20,
            P::Addu {
                rd: R::T2,
                rs: R::T0,
                rt: R::ZERO,
            },
        ),
    ];
    let a = RegisterAnalysis::<PsxR3000A>::analyze(&code, 0, &[t, u]).unwrap();
    assert_eq!(a.graph().predecessors(4).unwrap(), [2, 3]);
    assert_eq!(a.pending(4).collect::<Vec<_>>(), [(3, &t)]);
    assert_eq!(a.before(4, &t).unwrap().constant, Some(9));
    assert_eq!(a.before(5, &u).unwrap().constant, Some(0x89));
    let merged = a.before(5, &t).unwrap();
    assert_eq!(merged.constant, None);
    assert_eq!(merged.definitions, BTreeSet::from([Write(0), Write(3)]));
    assert_eq!(a.uses(Write(0), &t), Some(vec![4, 5]));
    assert_eq!(a.uses(Write(3), &t), Some(vec![5]));
    assert_eq!(a.uses(Write(4), &u), Some(vec![]));
    assert_eq!(a.uses(Write(2), &t), None);
    assert_eq!(a.uses(Write(42), &t), None);
    assert_eq!(a.uses(Entry, &Gpr(R::A0)), None);
    let end = RegisterAnalysis::<PsxR3000A>::analyze(&code[..4], 0, &[]).unwrap();
    assert_eq!(end.graph().external_successors(3).unwrap(), [16]);
    assert_eq!(end.delayed_write(3), Some(&t));
}

#[test]
fn duplicate_and_unaligned_inputs_fail_even_for_valid_merge_loads() {
    let t = Gpr(R::T0);
    let code = [
        (
            0,
            P::Lwl {
                rt: R::T0,
                base: R::A0,
                offset: 3,
            },
        ),
        (
            4,
            P::Lwr {
                rt: R::T0,
                base: R::A0,
                offset: 0,
            },
        ),
    ];
    let run =
        |code: &[_], locations: &[_]| RegisterAnalysis::<PsxR3000A>::analyze(code, 0, locations);
    assert_eq!(run(&code, &[t]).unwrap().delayed_write(1), Some(&t));
    assert!(matches!(
        run(&code[..1], &[t, t]),
        Err(AnalysisError::Register(1))
    ));
    assert!(matches!(
        run(&[(0, P::nop()), (0, P::nop())], &[]),
        Err(AnalysisError::Flow(FlowError::DuplicateLocation))
    ));
    assert!(RegisterAnalysis::<PsxR3000A>::analyze(&[(2, P::nop())], 2, &[]).is_err());
    let zero = Gpr(R::ZERO);
    let nop = RegisterAnalysis::<PsxR3000A>::analyze(&[(0, P::nop()), (4, P::nop())], 0, &[zero])
        .unwrap();
    assert_eq!(nop.before(1, &zero).unwrap().constant, Some(0));
}

#[test]
fn v30_bit_field_memory_updates_preserve_the_length_register() {
    // NEC pp. 81–82, 92–93. CL is the bit offset, DL is an input only.
    use v30::{AnalysisPoint, CodeLocation, InterruptState, Location, Register8 as B, V30};
    let pc = |off| CodeLocation { seg: 2, off };
    let dl = Location::Register8(B::DL);
    for op in [0x31, 0x33] {
        let bytes = [0xb1, 1, 0xb2, 7, 0x0f, op, 0xd1, 0x90];
        let code = [0, 2, 4, 7].map(|offset| {
            (
                pc(offset as u16),
                v30::decode_bytes(&bytes[offset..]).unwrap().instruction,
            )
        });
        let a = RegisterAnalysis::<V30>::analyze(
            &code,
            AnalysisPoint::new(pc(0), InterruptState::Enabled),
            std::slice::from_ref(&dl),
        )
        .unwrap();
        assert_eq!(a.uses(Write(1), &dl).unwrap(), [2]);
        let value = a.before(3, &dl).unwrap();
        assert_eq!(value.constant, Some(7));
        assert_eq!(value.definitions, BTreeSet::from([Write(1)]));
    }
}

#[test]
fn v30_byte_sign_extension_preserves_the_low_byte_definition() {
    use v30::{
        AnalysisPoint, CodeLocation, InterruptState, Location::Register8, Register8 as B, V30,
    };
    let pc = |off| CodeLocation { seg: 2, off };
    let (al, ah) = (Register8(B::AL), Register8(B::AH));
    for byte in [0, 0x7f, 0x80, 0xff] {
        let bytes = [0xb0, byte, 0x98, 0x90]; // MOV AL, byte / CVTBW / NOP
        let code = [0, 2, 3].map(|i| {
            (
                pc(i as u16),
                v30::decode_bytes(&bytes[i..]).unwrap().instruction,
            )
        });
        let analysis = RegisterAnalysis::<V30>::analyze(
            &code,
            AnalysisPoint::new(pc(0), InterruptState::Enabled),
            &[al.clone(), ah.clone()],
        )
        .unwrap();
        let input = analysis.before(2, &al).unwrap();
        assert_eq!(input.constant, Some(u32::from(byte)));
        assert_eq!(input.definitions, BTreeSet::from([Write(0)]));
        assert_eq!(
            analysis.before(2, &ah).unwrap().definitions,
            BTreeSet::from([Write(1)])
        );
    }
}

#[test]
fn v30_lahf_cannot_reuse_parity_after_an_undefined_result() {
    // NEC Table 2-1 and pp. 81, 92, 144, 163. In CMP → op → LAHF,
    // SET1 preserves P. EXT, INS and TEST1 leave it undefined.
    use v30::{AnalysisPoint, CodeLocation, Flag, InterruptState, Location, V30};
    let pc = |off| CodeLocation { seg: 2, off };
    let parity = Location::Flag(Flag::Parity);
    for (op, selector, writer) in [
        (0x14, 0xc2, 0),
        (0x33, 0xd1, 1),
        (0x31, 0xd1, 1),
        (0x10, 0xc2, 1),
    ] {
        let bytes = [0x3c, 0, 0x0f, op, selector, 0x9f];
        let code = [0, 2, 5].map(|i| {
            (
                pc(i as u16),
                v30::decode_bytes(&bytes[i..]).unwrap().instruction,
            )
        });
        let analysis = RegisterAnalysis::<V30>::analyze(
            &code,
            AnalysisPoint::new(pc(0), InterruptState::Enabled),
            std::slice::from_ref(&parity),
        )
        .unwrap();
        let value = analysis.before(2, &parity).unwrap();
        assert_eq!(
            value.definitions,
            BTreeSet::from([Write(writer)]),
            "{op:02X}"
        );
        assert_eq!(analysis.uses(Write(writer), &parity).unwrap(), [2]);
    }
}
