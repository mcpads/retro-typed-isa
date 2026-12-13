//! Direct data permissions use physical byte sets. Test width, direction,
//! projections, scratch stack isolation, replay and overlapping registers.
use checked_trampoline::{Error, Hook, Memory, Options};
use typed_isa_core::AccessKind;
use v30 as v;
use w65c816 as w;

type W = w::W65C816M16X16;
fn bank(bank: u8, pc: u16) -> w::CodeLocation {
    w::CodeLocation::new(bank, pc)
}
fn native(payload: &[w::Instruction]) -> Hook<'_, W> {
    let point = |b| w::AnalysisPoint::new(bank(b, 0x8000), w::CpuMode::NATIVE_M16_X16);
    Hook {
        entry: point(0x80),
        trampoline: point(0x81),
        original: &[0xaf, 0, 0x20, 0x7e],
        free: &[0; 32],
        payload,
        outputs: &[],
        stack_budget: 5,
        entries: &[],
        retained: &[],
    }
}

fn w_bytes(r: &w::Reference) -> Option<Vec<w::CodeLocation>> {
    let w::Reference::Data { address, byte_len } = *r else {
        return None;
    };
    (0..byte_len)
        .map(|i| {
            Some(bank(
                (address >> 16) as u8,
                (address as u16).checked_add(u16::from(i))?,
            ))
        })
        .collect()
}

fn key(l: &w::CodeLocation) -> u32 {
    l.to_u32() & 0x007f_ffff
}

#[test]
fn native_word_requires_both_bytes_in_the_correct_direction() {
    let payload = [w::Instruction::new(
        w::Mnemonic::Sta,
        w::AddressingMode::AbsoluteLong,
        w::Operand::Long(0x7e2002),
    )];
    let h = native(&payload);
    let read = [bank(0x7e, 0x2000), bank(0x7e, 0x2001)];
    let write = [bank(0x7e, 0x2002), bank(0x7e, 0x2003)];
    let stack = [bank(0, 0x1ffd), bank(0, 0x1ffe), bank(0, 0x1fff)];
    let opts = Options {
        memory: Some(Memory {
            read: &read,
            write: &write,
            stack: &stack,
        }),
        ..Options::default()
    };
    let p = h.check_with(&opts, key, w_bytes).unwrap();
    assert_eq!(
        p.body.bytes(),
        [0x8f, 2, 0x20, 0x7e, 0xaf, 0, 0x20, 0x7e, 0x6b]
    );
    assert_eq!(p.accesses.len(), 2);
    assert_eq!(
        (p.accesses[0].kind, &p.accesses[0].addresses),
        (AccessKind::Write, &write.to_vec())
    );
    assert_eq!(
        (p.accesses[1].kind, &p.accesses[1].addresses),
        (AccessKind::Read, &read.to_vec())
    );
    assert!(matches!(h.check(key, w_bytes), Err(Error::Memory(0))));
    for (r, w) in [
        (&read[..], &write[..1]),
        (&read[..1], &write[..]),
        (&write[..], &read[..]),
    ] {
        let opts = Options {
            memory: Some(Memory {
                read: r,
                write: w,
                stack: &stack,
            }),
            ..Options::default()
        };
        assert!(matches!(
            h.check_with(&opts, key, w_bytes),
            Err(Error::Memory(_))
        ));
    }
    assert!(matches!(
        h.check_with(&opts, key, |_| Some(vec![])),
        Err(Error::Memory(0))
    ));
    assert!(matches!(
        h.check_with(&opts, key, |_| Some(read.to_vec())),
        Err(Error::Memory(0))
    ));
    for first in [bank(0xfe, 0x2003), bank(0, 0x8001), stack[1]] {
        let bad_stack = [first, stack[1], stack[2]];
        let opts = Options {
            memory: Some(Memory {
                read: &read,
                write: &write,
                stack: &bad_stack,
            }),
            ..Options::default()
        };
        assert!(matches!(
            h.check_with(&opts, key, w_bytes),
            Err(Error::Overlap)
        ));
    }
}

fn addr(off: u16) -> v::CodeLocation {
    v::CodeLocation { seg: 0x1000, off }
}
fn v_hook(payload: &[v::Instruction]) -> Hook<'_, v::V30> {
    let point = |n| v::AnalysisPoint::new(addr(n), v::InterruptState::Enabled);
    Hook {
        entry: point(0x100),
        trampoline: point(0x200),
        original: &[0xb8, 1, 0],
        free: &[0; 32],
        payload,
        outputs: &[],
        stack_budget: 4,
        entries: &[],
        retained: &[],
    }
}
fn direct(offset: u16) -> v::Operand {
    v::Operand::Mem(
        v::EffectiveAddress::new(
            None,
            v::EffectiveAddressBase::Direct,
            v::EffectiveAddressDisplacement::Absolute(offset),
            v::OperandSize::Word,
        )
        .unwrap(),
    )
}

#[test]
fn segmented_access_requires_a_resolved_contiguous_projection_disjoint_from_code() {
    use v::{Instruction::Mov, Operand::Reg16, Register16};
    let payload = [Mov {
        dest: direct(0x300),
        src: Reg16(Register16::BX),
    }];
    let h = v_hook(&payload);
    let word = [addr(0x300), addr(0x301)];
    let stack = [addr(0x600), addr(0x601)];
    let ds = v::Location::SegmentRegister(v::SegmentRegister::DS);
    let opts = Options {
        bindings: &[(ds.clone(), 0x1000)],
        memory: Some(Memory {
            read: &[],
            write: &word,
            stack: &stack,
        }),
        ..Options::default()
    };
    let key = |a: &v::CodeLocation| a.linear() & 0xfffff;
    let p = h.check_with(&opts, key, |_| Some(word.to_vec())).unwrap();
    assert_eq!(&p.body.bytes()[..4], &[0x89, 0x1e, 0, 3]);
    assert_eq!(p.accesses[0].addresses, word);
    for projection in [
        None,
        Some(vec![word[0]]),
        Some(vec![word[1], word[0]]),
        Some(vec![word[0]; 2]),
    ] {
        assert!(matches!(
            h.check_with(&opts, key, |_| projection.clone()),
            Err(Error::Memory(0))
        ));
    }
    let mirror = |off| v::CodeLocation { seg: 0x0fe0, off };
    let projection = |_: &v::Reference| Some(vec![mirror(0x300), mirror(0x301)]);
    assert!(matches!(
        h.check_with(&opts, key, projection),
        Err(Error::Memory(0))
    ));
    let mirrored = Options {
        bindings: &[(ds, 0x0fe0)],
        ..opts
    };
    assert!(matches!(
        h.check_with(&mirrored, key, projection),
        Err(Error::Overlap)
    ));
}

#[test]
fn preserve_beats_a_dead_write_including_partial_views_and_allows_a_matched_save() {
    use v::{Instruction::*, Operand::Reg16, Register16};
    let payload = [
        Push {
            src: Reg16(Register16::AX),
        },
        Mov {
            dest: Reg16(Register16::AX),
            src: v::Operand::Imm16(33),
        },
        Pop {
            dest: Reg16(Register16::AX),
        },
    ];
    let al = v::Location::Register8(v::Register8::AL);
    let protected = [al];
    let opts = Options {
        preserve: &protected,
        ..Options::default()
    };
    let h = v_hook(&payload[1..2]);
    h.check(|p| *p, |_| None).unwrap();
    assert!(matches!(
        h.check_with(&opts, |p| *p, |_| None),
        Err(Error::Live(0, _))
    ));
    v_hook(&payload)
        .check_with(&opts, |p| *p, |_| None)
        .unwrap();
    let outputs = [v::Location::Register16(Register16::AX)];
    let conflict = Hook {
        outputs: &outputs,
        ..h
    };
    assert!(matches!(
        conflict.check_with(&opts, |p| *p, |_| None),
        Err(Error::Protected(_))
    ));
}

#[test]
fn fixed_address_inputs_resolve_indexed_and_direct_page_data_without_wrapping() {
    use w::{Location::Register, RegisterLocation::*, Width::*};
    let read = [
        bank(0x7e, 0x2011),
        bank(0x7e, 0x2012),
        bank(0x7e, 0x4000),
        bank(0x7e, 0x4001),
    ];
    let write = [
        bank(0x7e, 0x3022),
        bank(0x7e, 0x3023),
        bank(0, 0x40b),
        bank(0, 0x40c),
    ];
    let stack = [bank(0, 0x1ffd), bank(0, 0x1ffe), bank(0, 0x1fff)];
    let regs = [
        (Register(DataBank), 0x7e),
        (Register(X(Sixteen)), 0x3000),
        (Register(Y(Sixteen)), 0x2000),
        (Register(DirectPage), 0x400),
    ];
    let h = Hook {
        original: &[0xb9, 0x11, 0, 0x9d, 0x22, 0, 0xad, 0, 0x40, 0x85, 0x0b],
        ..native(&[])
    };
    let check = |bindings: &[(w::Location, u32)]| {
        let opts = Options {
            bindings,
            memory: Some(Memory {
                read: &read,
                write: &write,
                stack: &stack,
            }),
            ..Options::default()
        };
        h.check_with(&opts, key, w_bytes)
    };
    let plan = check(&regs).unwrap();
    assert_eq!(plan.accesses.len(), 4);
    for (i, expected) in [&read[..2], &write[..2], &read[2..], &write[2..]]
        .into_iter()
        .enumerate()
    {
        assert_eq!(plan.accesses[i].instruction, i);
        assert_eq!(plan.accesses[i].addresses, expected);
    }
    for n in 0..4 {
        let mut bad = regs.to_vec();
        bad.remove(n);
        assert!(matches!(check(&bad), Err(Error::Memory(_))));
        let mut bad = regs.to_vec();
        bad[n].1 = 0xffff;
        assert!(check(&bad).is_err());
    }
    let mut duplicate = regs.to_vec();
    duplicate.push(regs[0].clone());
    assert!(matches!(check(&duplicate), Err(Error::Binding(4))));
    let mut width = regs.clone();
    width[1].0 = Register(X(Eight));
    assert!(matches!(check(&width), Err(Error::Binding(1))));
    let changed = Hook {
        original: &[0xe8, 0x9d, 0x22, 0],
        ..h
    };
    let opts = Options {
        bindings: &regs,
        memory: Some(Memory {
            read: &read,
            write: &write,
            stack: &stack,
        }),
        ..Options::default()
    };
    assert!(matches!(
        changed.check_with(&opts, key, w_bytes),
        Err(Error::Binding(1))
    ));
}

#[test]
fn bound_segment_and_register_offsets_cover_modrm_pairs_and_immediate_stores() {
    use v::{
        Location::{Register16, SegmentRegister},
        Register16 as R, SegmentRegister as G,
    };
    let ss = SegmentRegister(G::SS);
    let ds = SegmentRegister(G::DS);
    let es = SegmentRegister(G::ES);
    let si = Register16(R::SI);
    let bp = Register16(R::BP);
    let di = Register16(R::DI);
    let stack = [addr(0x600), addr(0x601)];
    let word = [addr(0x300), addr(0x301)];
    let check = |code: &[u8], bindings: &[(v::Location, u32)]| {
        let opts = Options {
            bindings,
            memory: Some(Memory {
                read: &word,
                write: &word,
                stack: &stack,
            }),
            ..Options::default()
        };
        let h = Hook {
            original: code,
            ..v_hook(&[])
        };
        h.check_with(&opts, |p| p.linear(), |_| Some(word.to_vec()))
            .map(|p| p.accesses)
    };
    // MOV AX,[SI] and CMP AL,imm8.
    let reg = &[0x8b, 0x04, 0x3c, 0x42];
    let ops = check(reg, &[(ds.clone(), 0x1000), (si.clone(), 0x300)]).unwrap();
    assert_eq!(ops[0].kind, AccessKind::Read);
    assert_eq!(ops[0].addresses, word);
    assert!(check(reg, &[(ds.clone(), 0x1000)]).is_err());
    assert!(check(reg, &[(es.clone(), 0x1000), (si.clone(), 0x300)]).is_err());
    // [BP+SI-4] defaults to SS. A DS binding cannot authorize it.
    let pair = &[0x8b, 0x42, 0xfc];
    check(
        pair,
        &[
            (ss.clone(), 0x1000),
            (bp.clone(), 0x204),
            (si.clone(), 0x100),
        ],
    )
    .unwrap();
    assert!(
        check(
            pair,
            &[(ds, 0x1000), (bp.clone(), 0x204), (si.clone(), 0x100)]
        )
        .is_err()
    );
    assert!(check(pair, &[(ss, 0x1000), (bp, 0xff04), (si.clone(), 0x400)]).is_err());
    // MOV word ES:[DI+2],1234h
    let imm = &[0x26, 0xc7, 0x45, 2, 0x34, 0x12];
    let ops = check(imm, &[(es, 0x1000), (di, 0x2fe)]).unwrap();
    assert_eq!(ops[0].kind, AccessKind::Write);
    assert_eq!(ops[0].addresses, word);
    assert!(matches!(
        check(
            &[0x8b, 0x34, 0x90],
            &[(SegmentRegister(G::DS), 0x1000), (si, 0x300)]
        ),
        Err(Error::Binding(1))
    ));
}

#[test]
fn even_granted_ram_cannot_alias_resume_retained_code_or_a_live_reference() {
    use typed_isa_core::StaticSemantics;
    use w::{AddressingMode, Instruction, Mnemonic, Operand};
    let point = |b, p| w::AnalysisPoint::new(bank(b, p), w::CpuMode::NATIVE_M16_X16);
    let read = [bank(0x7e, 0x2000), bank(0x7e, 0x2001)];
    let stack = [bank(0, 0x1ffd), bank(0, 0x1ffe), bank(0, 0x1fff)];
    let opts = Options {
        memory: Some(Memory {
            read: &read,
            write: &[],
            stack: &stack,
        }),
        ..Options::default()
    };
    let entry = [point(0xfe, 0x2001)];
    let h = Hook {
        entries: &entry,
        ..native(&[])
    };
    assert!(matches!(
        h.check_with(&opts, key, w_bytes),
        Err(Error::Overlap)
    ));
    let retained = Instruction::new(Mnemonic::Nop, AddressingMode::Implied, Operand::None);
    let code = W::analyze_sequence([(point(0xfe, 0x2000), &retained)]).unwrap();
    let h = Hook {
        retained: &[&code],
        ..native(&[])
    };
    assert!(matches!(
        h.check_with(&opts, key, w_bytes),
        Err(Error::Overlap)
    ));
    let load = Instruction::new(
        Mnemonic::Lda,
        AddressingMode::AbsoluteLong,
        Operand::Long(0x801ffd),
    );
    let code = W::analyze_sequence([(point(0x83, 0x8000), &load)]).unwrap();
    let h = Hook {
        retained: &[&code],
        ..native(&[])
    };
    assert!(matches!(
        h.check_with(&opts, key, w_bytes),
        Err(Error::Overlap)
    ));
    let bad_stack = [bank(0, 0x8004), stack[1], stack[2]];
    let bad = Options {
        memory: Some(Memory {
            read: &read,
            write: &[],
            stack: &bad_stack,
        }),
        ..Options::default()
    };
    assert!(matches!(
        native(&[]).check_with(&bad, key, w_bytes),
        Err(Error::Overlap)
    ));
}
