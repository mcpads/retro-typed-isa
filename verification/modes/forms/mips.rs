//! MIPS I / III, EE and Allegrex. A jump index and a branch offset
//! both specify whole words. A valid target outside the range at
//! zero can be encoded near its own address. A bad low bit cannot.
use super::{Mismatches, TypedIsa};

fn target<P: TypedIsa>(
    m: &mut Mismatches,
    i: P::Instruction,
    near: P::CodeLocation,
    far: P::CodeLocation,
    aligned: bool,
) {
    m.probe::<P>(near, &i, aligned);
    assert!(P::encode_one(&i, &far).is_err(), "{} {i:?}", P::PROFILE_ID);
}
const HERE: u32 = 0x8fff_fffc;
const THERE: u32 = 0x9000_0000;

#[test]
fn psx_fields() {
    use psx_r3000a::{Instruction as I, PsxR3000A as P, Register as G};
    let mut m = Mismatches::default();
    for n in 0..32 {
        let rt = G::new(n).unwrap();
        for rd in 0..=255 {
            for i in [I::Mfc0 { rt, rd }, I::Mtc0 { rt, rd }] {
                m.simple::<P>(i, matches!(rd,3|5..=9|11..=31));
            }
            for i in [
                I::Mfc2 { rt, rd },
                I::Mtc2 { rt, rd },
                I::Cfc2 { rt, rd },
                I::Ctc2 { rt, rd },
                I::Lwc2 {
                    rt: rd,
                    base: rt,
                    offset: i16::MIN,
                },
                I::Swc2 {
                    rt: rd,
                    base: rt,
                    offset: i16::MAX,
                },
            ] {
                m.simple::<P>(i, rd < 32);
            }
            for i in [
                I::Sll {
                    rt,
                    rd: rt,
                    shift: rd,
                },
                I::Srl {
                    rt,
                    rd: rt,
                    shift: rd,
                },
                I::Sra {
                    rt,
                    rd: rt,
                    shift: rd,
                },
            ] {
                m.simple::<P>(i, rd < 32);
            }
        }
    }
    for code in [0, 0xfffff, 0x100000, u32::MAX] {
        m.simple::<P>(I::Break { code }, code < 1 << 20);
        m.simple::<P>(I::Syscall { code }, code < 1 << 20);
    }
    for t in THERE..THERE + 8 {
        for i in [
            I::J { target: t },
            I::Beq {
                rs: G::ZERO,
                rt: G::ZERO,
                target: t,
            },
        ] {
            target::<P>(&mut m, i, HERE, 0, t % 4 == 0);
        }
    }
    m.finish();
}

#[test]
fn vr_fields() {
    use vr4300::{
        EqualityCondition::Equal, GeneralRegister as G, Instruction as I, Vr4300Fr0 as Paired,
        Vr4300Fr1 as Wide,
    };
    let mut m = Mismatches::default();
    let left = G::new(2).unwrap();
    let right = G::new(5).unwrap();
    let here = 0xffff_ffff_8fff_fffcu64;
    for t in here + 4..here + 12 {
        for i in [
            I::Jump {
                link: true,
                target: t,
            },
            I::EqualityBranch {
                condition: Equal,
                likely: false,
                left,
                right,
                target: t,
            },
        ] {
            target::<Paired>(&mut m, i, here, 0, t % 4 == 0);
            target::<Wide>(&mut m, i, here, 0, t % 4 == 0);
        }
    }
    for code in [0, 0xfffff, 0x100000, u32::MAX] {
        for i in [I::Breakpoint { code }, I::SystemCall { code }] {
            m.probe::<Paired>(here, &i, code < 1 << 20);
            m.probe::<Wide>(here, &i, code < 1 << 20);
        }
    }
    m.finish();
}

#[test]
fn allegrex_fields() {
    use allegrex::{
        Allegrex as P, EqualityCondition::Equal, GeneralRegister as G, Instruction as I,
    };
    let mut m = Mismatches::default();
    let left = G::new(1).unwrap();
    let right = G::new(6).unwrap();
    for t in THERE..THERE + 8 {
        for i in [
            I::Jump {
                link: false,
                target: t,
            },
            I::EqualityBranch {
                condition: Equal,
                likely: true,
                left,
                right,
                target: t,
            },
        ] {
            target::<P>(&mut m, i, HERE, 0, t % 4 == 0);
        }
    }
    for code in [0, 0xfffff, 0x100000, u32::MAX] {
        for i in [I::Break { code }, I::SystemCall { code }] {
            m.probe::<P>(HERE, &i, code < 1 << 20);
        }
    }
    m.finish();
}

#[test]
fn ee_fields() {
    use r5900::{
        GeneralRegister as G, Instruction as I, InstructionForm::*, Operands as O, R5900 as P,
    };
    let mut m = Mismatches::default();
    let left = G::new(2).unwrap();
    let right = G::new(6).unwrap();
    for t in THERE..THERE + 8 {
        for (form, ops) in [
            (Jal, O::Jump { target: t }),
            (
                Beq,
                O::BranchTwo {
                    left,
                    right,
                    target: t,
                },
            ),
            (
                Blez,
                O::BranchOne {
                    source: left,
                    target: t,
                },
            ),
            (Bc0f, O::Branch { target: t }),
        ] {
            let i = I::new(form, ops).unwrap();
            target::<P>(&mut m, i, HERE, 0, t % 4 == 0);
        }
    }
    m.finish();
}

// PSX-SPX, GTE Command Encoding. A selector may be functionally
// ignored, but it must still fit its physical field.
#[test]
fn psx_gte_fields() {
    use psx_r3000a::{GteCommand, GteOpcode, Instruction as I, PsxR3000A as P};
    let mut m = Mismatches::default();
    for opcode in GteOpcode::ALL {
        let command = GteCommand {
            opcode,
            fake: 31,
            shift_fraction: true,
            matrix: 3,
            vector: 3,
            control_vector: 3,
            limit_unsigned: true,
        };
        for value in 0..=u8::MAX {
            m.simple::<P>(
                I::Gte(GteCommand {
                    fake: value,
                    ..command
                }),
                value < 32,
            );
            for fields in [
                GteCommand {
                    matrix: value,
                    ..command
                },
                GteCommand {
                    vector: value,
                    ..command
                },
                GteCommand {
                    control_vector: value,
                    ..command
                },
            ] {
                m.simple::<P>(I::Gte(fields), value < 4);
            }
        }
    }
    m.finish();
}
