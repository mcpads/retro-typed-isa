//! W65C816 multi-mode entry declarations, through the public assembler.
use super::Rows;
use typed_isa_core::{EntryModeFailure as Failure, LocalControlFailure};
use w65c816::{
    AddressingMode as A, Assembler, AssemblerError as Error, CodeLocation, CpuMode as Mode,
    Instruction as Inst, Mnemonic as M, Operand as O,
};

const MODES: [Mode; 5] = [
    Mode::NATIVE_M16_X16,
    Mode::NATIVE_M16_X8,
    Mode::NATIVE_M8_X16,
    Mode::NATIVE_M8_X8,
    Mode::Emulation,
];
const BASE: CodeLocation = at(0);
const fn at(k: u16) -> CodeLocation {
    CodeLocation::new(0x80, 0x8000 + k)
}

fn code(m: Mode) -> u32 {
    MODES.iter().position(|v| *v == m).unwrap() as u32
}

fn choices(mask: u32) -> Vec<Mode> {
    MODES
        .into_iter()
        .filter(|m| mask & (1 << code(*m)) != 0)
        .collect()
}

fn nop() -> Inst {
    Inst::new(M::Nop, A::Implied, O::None)
}
fn status(a: u32) -> Inst {
    Inst::new(
        if a < 4 { M::Rep } else { M::Sep },
        A::ImmediateByte,
        O::Byte((a as u8 % 4) * 16),
    )
}

fn settle(rows: &mut Rows, lower: Mode) {
    for mask in 1..32 {
        let admitted = choices(mask);
        for a in 0..8 {
            for b in 0..8 {
                let mut asm = Assembler::new();
                let declared = admitted.iter().copied().chain([admitted[0]]);
                asm.label("entry")
                    .emit(status(a))
                    .emit(status(b))
                    .label("body")
                    .emit(nop())
                    .declare_entry_modes("entry", declared, "body");
                let actual = match asm.assemble(BASE, lower) {
                    Ok(p) => {
                        let [record] = p.entry_modes() else {
                            panic!("missing declaration")
                        };
                        assert_eq!(record.entry, BASE);
                        assert_eq!(record.settled, at(4));
                        assert_eq!(record.modes, admitted);
                        let [start, mid, end] = p.instruction_modes() else {
                            panic!("wrong length")
                        };
                        assert_eq!(*start, lower);
                        assert_eq!(*end, record.settled_mode);
                        vec![1, code(*mid), code(*end)]
                    }
                    Err(Error::EntryMode(e)) => {
                        assert_eq!(e.entry, BASE);
                        assert!(admitted.contains(&e.mode.unwrap()));
                        match e.failure {
                            Failure::EffectsMismatch => assert!([at(0), at(2)].contains(&e.at)),
                            Failure::StateMismatch { arrival, required } => {
                                assert_eq!(e.at, at(4));
                                assert_ne!(arrival, required);
                            }
                            _ => panic!("{e:?}"),
                        }
                        vec![0]
                    }
                    Err(e) => panic!("{e:?}"),
                };
                rows.check("settle", &[code(lower), mask, a, b], actual);
            }
        }
    }
}

fn admission(rows: &mut Rows, lower: Mode) {
    for mask in 0..32 {
        let admitted = choices(mask);
        for arrival in MODES {
            let args = [code(lower), mask, code(arrival)];
            let expected = rows.expected("admission", &args);
            for symbolic in [false, true] {
                let mut asm = Assembler::new();
                if symbolic {
                    asm.emit_label_ref(M::Beq, A::Relative8, "entry");
                } else {
                    asm.emit(Inst::new(M::Beq, A::Relative8, O::Relative8(0)));
                }
                asm.label("entry")
                    .label("alias")
                    .assume_mode(lower)
                    .emit(status(7))
                    .label("body")
                    .emit(nop());
                if mask != 0 {
                    asm.declare_entry_modes("alias", admitted.iter().copied(), "body");
                }
                let actual = match asm.assemble(BASE, arrival) {
                    Ok(p) => {
                        assert_eq!(p.bytes(), [0xf0, 0, 0xe2, 0x30, 0xea]);
                        assert_eq!(p.entry_modes().len(), usize::from(mask != 0));
                        0
                    }
                    Err(Error::LocalControl(e)) => {
                        assert_eq!(e.site.target, at(2));
                        assert_eq!(e.labels, ["alias", "entry"]);
                        match &e.failure {
                            LocalControlFailure::StateMismatch {
                                arrival: a,
                                required,
                            } => {
                                assert_eq!((*a, *required), (arrival, lower));
                                1
                            }
                            LocalControlFailure::UnadmittedState {
                                arrival: a,
                                admitted: s,
                            } => {
                                assert_eq!(*a, arrival);
                                assert_eq!(*s, admitted);
                                2
                            }
                            _ => panic!("{e:?}"),
                        }
                    }
                    Err(Error::EntryMode(e)) => {
                        assert_eq!(e.entry, at(2));
                        assert!(matches!(
                            e.failure,
                            Failure::EffectsMismatch | Failure::StateMismatch { .. }
                        ));
                        3
                    }
                    Err(e) => panic!("{e:?}"),
                };
                assert_eq!(expected, [actual], "admission {args:?} {symbolic}");
            }
        }
    }
}

fn observed(rows: &mut Rows) {
    for &lower in &MODES[..4] {
        let operand = |narrow| {
            if narrow {
                O::Byte(0x12)
            } else {
                O::Word(0x1234)
            }
        };
        let variants = [
            Inst::new(M::Lda, A::Immediate, operand(code(lower) >= 2)),
            Inst::new(M::Ldx, A::Immediate, operand(code(lower) % 2 == 1)),
            Inst::new(M::Lda, A::Absolute, O::Word(0x1234)),
            Inst::new(M::Lda, A::AbsoluteX, O::Word(0x1234)),
            Inst::new(M::Ldx, A::Absolute, O::Word(0x1234)),
            Inst::new(M::Xce, A::Implied, O::None),
            Inst::new(M::Plp, A::Implied, O::None),
            Inst::new(M::Bra, A::Relative8, O::Relative8(0)),
        ];
        for &actual in &MODES[..4] {
            for k in 0..=variants.len() {
                let mut asm = Assembler::new();
                asm.label("entry");
                if let Some(op) = variants.get(k) {
                    asm.emit(op.clone());
                } else {
                    asm.data([0xea]);
                }
                asm.assume_mode(lower)
                    .emit(status(7))
                    .label("body")
                    .emit(nop())
                    .declare_entry_modes("entry", [actual], "body");
                let reason = match asm.assemble(BASE, lower) {
                    Ok(p) => {
                        assert_eq!(p.entry_modes()[0].settled_mode, Mode::NATIVE_M8_X8);
                        0
                    }
                    Err(Error::EntryMode(e)) => {
                        assert_eq!((e.entry, e.at), (BASE, BASE));
                        match e.failure {
                            Failure::EncodingMismatch => 1,
                            Failure::EffectsMismatch => 2,
                            Failure::UnavailableState => 3,
                            Failure::UnsupportedControl => 4,
                            Failure::NotInstruction => 5,
                            _ => panic!("{e:?}"),
                        }
                    }
                    Err(e) => panic!("{e:?}"),
                };
                rows.check(
                    "mode-input",
                    &[code(lower), code(actual), k as u32],
                    [reason],
                );
            }
        }
    }
    for lower in MODES {
        for actual in MODES {
            let mut asm = Assembler::new();
            asm.label("entry")
                .emit(nop())
                .assume_mode(lower)
                .label("body")
                .emit(nop())
                .declare_entry_modes("entry", [actual], "body");
            let result = asm.assemble(BASE, actual);
            if let Err(e) = &result {
                let Error::EntryMode(e) = e else {
                    panic!("{e:?}")
                };
                assert_eq!(e.at, at(1));
                assert_eq!(
                    e.failure,
                    Failure::StateMismatch {
                        arrival: actual,
                        required: lower
                    }
                );
            }
            rows.check(
                "assumption",
                &[code(lower), code(actual)],
                [result.is_ok().into()],
            );
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for lower in MODES {
        settle(rows, lower);
        admission(rows, lower);
    }
    observed(rows);
}
