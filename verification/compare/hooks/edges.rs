//! Both code windows, reserved operands and literal reachability.
use super::Rows;
use checked_trampoline::{Error, Hook, LinkMode, Options, relocate};
use psx_r3000a as p;
use sh2 as h;
use typed_isa_core::{StaticSemantics, TypedIsa};
use v30 as v;

fn at(off: u16) -> v::AnalysisPoint {
    v::AnalysisPoint::new(
        v::CodeLocation { seg: 0x1000, off },
        v::InterruptState::Enabled,
    )
}

fn v30() -> Hook<'static, v::V30> {
    Hook {
        entry: at(0x100),
        trampoline: at(0x200),
        original: &[0xb8, 1, 0, 0x90],
        free: &[0; 16],
        payload: &[],
        outputs: &[],
        stack_budget: 2,
        entries: &[],
        retained: &[],
    }
}

fn windows(rows: &mut Rows) {
    let key = |p: &v::CodeLocation| p.linear() & 0xfff;
    for mirror in [0, 0x1000] {
        for pc in 0xfa + mirror..=0x107 + mirror {
            let h = Hook {
                trampoline: at(pc),
                ..v30()
            };
            let result = match h.check(key, |_| None) {
                Ok(_) => 0,
                Err(Error::Placement) => 1,
                Err(Error::Overlap) => 2,
                Err(e) => panic!("{e:?} {pc:#x}"),
            };
            rows.check("hook-window", &[pc.into()], [result]);
        }
        for (base, n) in [(0x100, 4), (0x200, 5)] {
            for target in base + mirror - 1..=base + mirror + n {
                let expected = rows.expected("hook-entry", &[target.into()]);
                let h = Hook {
                    entries: &[at(target)],
                    ..v30()
                };
                let result = h.check(key, |_| None);
                if let Err(e) = &result {
                    assert!(matches!(e, Error::Overlap), "{e:?} {target:#x}");
                }
                assert_eq!(
                    expected,
                    [u32::from(result.is_ok())],
                    "hook-entry {target:#x}"
                );
                let call = v::Instruction::Call {
                    target: v::CallTarget::Rel16(target.wrapping_sub(0x403) as i16),
                };
                let seq = v::V30::analyze_sequence([(at(0x400), &call)]).unwrap();
                let retained = [&seq];
                let h = Hook {
                    retained: &retained,
                    ..v30()
                };
                let result = h.check(key, |_| None);
                if let Err(e) = &result {
                    assert!(matches!(e, Error::Incoming(_)), "{e:?}");
                }
                assert_eq!(
                    expected,
                    [u32::from(result.is_ok())],
                    "retained {target:#x}"
                );
            }
        }
    }
}

fn sh(route: u32, reg: u32, write: bool, replay: bool) -> Result<(), Error> {
    use h::{Instruction as I, Location as L, Register as R, Sh2};
    let r = R::new(reg as u8).unwrap();
    let op = if write {
        I::MovImm { rn: r, imm: 7 }
    } else {
        I::MovReg { rn: R::R1, rm: r }
    };
    let mut original = [0, 9, 0, 9, 0, 9, 0, 9];
    if replay {
        original[..2].copy_from_slice(Sh2::encode_one(&op, &0x1000).unwrap().as_slice());
    }
    let scratch = L::Register(R::R2);
    let options = Options {
        link: match route {
            0 => LinkMode::Default,
            1 => LinkMode::Clobber,
            _ => LinkMode::SaveIn(&scratch),
        },
        ..Options::default()
    };
    let ops = [op];
    let hook = Hook::<Sh2> {
        entry: 0x1000,
        trampoline: 0x1100,
        original: &original,
        free: &[0; 32],
        outputs: &[L::Pr, scratch, L::Register(R::R1), L::Register(R::SP)],
        entries: &[],
        retained: &[],
        payload: if replay { &[] } else { &ops },
        stack_budget: 0,
    };
    hook.check_with(&options, |a| *a, |_| None).map(|_| ())
}

fn psx(route: u32, reg: u32, write: bool, replay: bool) -> Result<(), Error> {
    use p::{Instruction as I, Location::Gpr, PsxR3000A, Register as R};
    let r = R::new(reg as u8).unwrap();
    let op = I::Addiu {
        rt: if write { r } else { R::T0 },
        rs: if write { R::ZERO } else { r },
        immediate: 7,
    };
    let mut original = [0; 24];
    if replay {
        original[..4].copy_from_slice(PsxR3000A::encode_one(&op, &0x1000).unwrap().as_slice());
    }
    let scratch = Gpr(R::T1);
    let target = Gpr(R::T2);
    let options = Options {
        link: match route {
            0 => LinkMode::Default,
            1 | 3 => LinkMode::Clobber,
            _ => LinkMode::SaveIn(&scratch),
        },
        target_register: (route >= 3).then_some(&target),
        ..Options::default()
    };
    let ops = [op];
    let hook = Hook::<PsxR3000A> {
        entry: 0x1000,
        trampoline: 0x1100,
        original: &original,
        free: &[0; 48],
        outputs: &[Gpr(R::T0), scratch, target, Gpr(R::SP), Gpr(R::RA)],
        entries: &[],
        retained: &[],
        payload: if replay { &[] } else { &ops },
        stack_budget: 0,
    };
    hook.check_with(&options, |a| *a, |_| None).map(|_| ())
}

fn reserved(rows: &mut Rows) {
    for (is_psx, routes, regs) in [
        (false, 3, &[1, 2, 15][..]),
        (true, 5, &[8, 9, 10, 29, 31][..]),
    ] {
        for route in 0..routes {
            for &reg in regs {
                let args = [is_psx.into(), route, reg];
                let expected = rows.expected("hook-reserved", &args);
                for write in [false, true] {
                    for replay in [false, true] {
                        let result = if is_psx {
                            psx(route, reg, write, replay)
                        } else {
                            sh(route, reg, write, replay)
                        };
                        if let Err(e) = &result {
                            assert!(matches!(e, Error::Link), "{args:?} {e:?}");
                        }
                        assert_eq!(
                            expected,
                            [u32::from(result.is_ok())],
                            "hook-reserved {args:?} write={write} replay={replay}"
                        );
                    }
                }
            }
        }
    }
}

fn literals(rows: &mut Rows) {
    use h::{Instruction::*, Register, Sh2};
    for kind in 0..3 {
        for src in [0x2000, 0x2002, 0xffff_fffc] {
            for dst in [0, 0x1ffc, 0x2000, 0x2002, 0x2004, 0x2200, 0xffff_fffc] {
                for disp in 0..=255 {
                    let rn = Register::R1;
                    let op = match kind {
                        0 => MovWPcRel { disp, rn },
                        1 => MovLPcRel { disp, rn },
                        _ => Mova { disp },
                    };
                    let actual = match relocate::<Sh2>(&op, &src, &dst) {
                        Ok(span) => {
                            assert_eq!(span.location, dst);
                            let [opcode, d] = *span.bytes.as_slice() else {
                                panic!()
                            };
                            assert_eq!(opcode, [0x91, 0xd1, 0xc7][kind as usize]);
                            vec![1, d.into()]
                        }
                        Err(Error::Relocation) => vec![0],
                        Err(e) => panic!("{e:?}"),
                    };
                    rows.check("hook-literal", &[kind, src, dst, disp.into()], actual);
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    windows(rows);
    reserved(rows);
    literals(rows);
}
