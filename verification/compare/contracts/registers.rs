//! Byte and word projections, coupled register writes and conditional origins.
use super::Rows;
use program_analysis::{Definition, RegisterAnalysis, Value};

fn known(n: Option<u32>) -> Vec<u32> {
    match n {
        None => vec![0],
        Some(n) => vec![1, n],
    }
}

// NEC U11301E Table 2-6 and Appendix A.1. The JZ and JMP reconverge at MOV AL.
fn halves(a: u32, b: u32, n: u32) -> Vec<u32> {
    use v30::{
        AnalysisPoint, CodeLocation, InterruptState,
        Location::{Register8 as Byte, Register16 as Word},
        Register8 as B, Register16 as W, V30,
    };
    let [al, ah] = (a as u16).to_le_bytes();
    let [bl, bh] = (b as u16).to_le_bytes();
    let bytes = [
        0x74, 5, 0xb8, al, ah, 0xeb, 3, 0xb8, bl, bh, 0xb0, n as u8, 0x86, 0xe0,
    ];
    let mut code = Vec::new();
    let mut off = 0;
    while off < bytes.len() {
        let op = v30::decode_bytes(&bytes[off..]).unwrap();
        code.push((
            CodeLocation {
                seg: 0,
                off: off as u16,
            },
            op.instruction,
        ));
        off += op.byte_len;
    }
    let (ax, hi, lo) = (Word(W::AX), Byte(B::AH), Byte(B::AL));
    let f = RegisterAnalysis::<V30>::analyze(
        &code,
        AnalysisPoint::new(code[0].0, InterruptState::Enabled),
        &[ax.clone(), hi.clone(), lo.clone()],
    )
    .unwrap();
    let at = |pos| {
        (0..code.len())
            .find(|&i| f.graph().input_index(i) == Some(pos))
            .unwrap()
    };
    let before = |l| f.before(at(4), l).unwrap().constant;
    let after = |pos, l| f.after(at(pos), l).unwrap().constant;
    let result = [
        before(&ax),
        before(&hi),
        before(&lo),
        after(4, &ax),
        after(5, &ax),
        after(5, &hi),
        after(5, &lo),
    ];
    let mut result: Vec<_> = result.into_iter().flat_map(known).collect();
    for (value, numbers) in [
        (f.after(at(1), &ax), f.values_after(at(1), &ax)),
        (f.after(at(3), &ax), f.values_after(at(3), &ax)),
        (f.before(at(4), &ax), f.values_before(at(4), &ax)),
        (f.after(at(4), &ax), f.values_after(at(4), &ax)),
    ] {
        let mut origins: Vec<_> = value
            .unwrap()
            .definitions
            .iter()
            .map(|writer| match writer {
                Definition::Write(i) => f.graph().input_index(*i).unwrap() as u32,
                Definition::Entry => panic!("both arms replace AX"),
            })
            .collect();
        origins.sort_unstable();
        result.push(origins.len() as u32);
        result.extend(origins);
        let numbers = numbers.unwrap();
        result.push(numbers.len() as u32);
        result.extend_from_slice(numbers);
    }
    result
}

// M68000PRM §§1 and 4. MOVE.L then MOVE.B/W to D0. Decode at real addresses.
fn data(old: u32, n: u32, width: u32) -> [u32; 3] {
    use m68000::{AnalysisPoint, CodeLocation, DataRegister::D0, Location, Mc68000, PrivilegeMode};
    let mut bytes = vec![0x20, 0x3c];
    bytes.extend(old.to_be_bytes());
    bytes.extend(if width == 1 {
        [0x10, 0x3c, 0, n as u8]
    } else {
        [0x30, 0x3c, (n >> 8) as u8, n as u8]
    });
    let pc = CodeLocation::new(0x100);
    let code = m68000::verify_placed_program(&bytes, pc)
        .unwrap()
        .into_iter()
        .map(|s| (s.location, s.instruction))
        .collect::<Vec<_>>();
    let regs = [1, 2, 4].map(|byte_len| Location::DataRegister {
        register: D0,
        byte_len,
    });
    let f = RegisterAnalysis::<Mc68000>::analyze(
        &code,
        AnalysisPoint::new(pc, PrivilegeMode::Supervisor),
        &regs,
    )
    .unwrap();
    regs.map(|r| f.after(1, &r).unwrap().constant.unwrap())
}

// WDC §§2.4, 2.7, 7.20. Fixed decode modes and explicit XBA.
fn wdc(hi: u8, lo: u8, case: u32) -> Option<u32> {
    use w65c816::{
        AccumulatorView::*, AnalysisPoint, CodeLocation, CpuMode as M, Location::Register,
        RegisterLocation::*, W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16, Width::*,
    };
    let (mode, bytes) = match case {
        0 => (M::NATIVE_M8_X16, vec![0xa9, lo, 0xaa]),
        1 => (M::NATIVE_M8_X16, vec![0xa9, hi, 0xeb, 0xa9, lo, 0xaa]),
        2 => (M::NATIVE_M8_X8, vec![0xa9, hi, 0xeb, 0xa9, lo, 0xaa]),
        3 => (M::NATIVE_M16_X8, vec![0xa9, lo, hi, 0xaa, 0x8a]),
        4 => (M::NATIVE_M16_X16, vec![0xa9, lo, hi, 0xeb, 0xaa]),
        _ => unreachable!(),
    };
    let mut code = Vec::new();
    let mut off = 0;
    while off < bytes.len() {
        let op = w65c816::decode_bytes(&bytes[off..], mode.widths()).unwrap();
        code.push((CodeLocation::new(0x80, off as u16), op.instruction));
        off += op.len;
    }
    let regs = [
        Accumulator(Low),
        Accumulator(High),
        Accumulator(Full),
        X(Eight),
        X(Sixteen),
    ]
    .map(Register);
    let at = AnalysisPoint::new(code[0].0, mode);
    macro_rules! last {
        ($cpu:ty,$r:expr) => {
            RegisterAnalysis::<$cpu>::analyze(&code, at, &regs)
                .unwrap()
                .after(code.len() - 1, &Register($r))
                .unwrap()
                .constant
        };
    }
    match case {
        0 | 1 => last!(W65C816M8X16, X(Sixteen)),
        2 => last!(W65C816M8X8, X(Eight)),
        3 => last!(W65C816M16X8, Accumulator(Full)),
        _ => last!(W65C816M16X16, X(Sixteen)),
    }
}

// SM83 and Z80 share the BC data layout. Supply each subset of B and C.
fn pairs(hi: u32, lo: u32, mask: u32, inc: bool) -> Vec<u32> {
    let inputs = |i| mask & (1u32 << i) != 0;
    let sm = {
        use sm83::{
            ByteRegister::{B, C},
            Instruction::*,
            Location::Register as R,
            Register16::Bc,
            Sm83,
        };
        let op = if inc {
            Increment16(Bc)
        } else {
            Decrement16(Bc)
        };
        let regs = [R(B), R(C)];
        let args = [(R(B), hi), (R(C), lo)]
            .into_iter()
            .enumerate()
            .filter_map(|(i, p)| inputs(i).then_some(p))
            .collect::<Vec<_>>();
        let f =
            RegisterAnalysis::<Sm83>::analyze_with_inputs(&[(0, op), (1, Nop)], 0, &regs, &args)
                .unwrap();
        [0, 1].map(|i| f.pair_before(i, Bc))
    };
    let z = {
        use z80::{
            ByteRegister::{B, C},
            Instruction::*,
            Location::ByteRegister as R,
            Register16::Bc,
            Z80,
        };
        let op = if inc { IncRR(Bc) } else { DecRR(Bc) };
        let regs = [R(B), R(C)];
        let args = [(R(B), hi), (R(C), lo)]
            .into_iter()
            .enumerate()
            .filter_map(|(i, p)| inputs(i).then_some(p))
            .collect::<Vec<_>>();
        let f = RegisterAnalysis::<Z80>::analyze_with_inputs(&[(0, op), (1, Nop)], 0, &regs, &args)
            .unwrap();
        [0, 1].map(|i| f.pair_before(i, Bc))
    };
    assert_eq!(sm, z);
    sm.into_iter()
        .flat_map(|n| known(n.map(u32::from)))
        .collect()
}

fn origins(v: &Value) -> Vec<u32> {
    let mut result = known(v.constant);
    result.extend(v.definitions.iter().map(|d| match d {
        Definition::Write(i) => *i as u32,
        Definition::Entry => panic!("the first unconditional write must kill the entry definition"),
    }));
    result
}

fn arm(old: u32, new: u32, cc: u32) -> Vec<u32> {
    use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register};
    use arm946e_s::{Arm946EsArm, ArmInstruction::Armv4T};
    let at = AnalysisPoint::arm(0x100, ProcessorMode::User);
    let r = Location::Register(at.register_location(Register::new(2).unwrap()));
    let ins = [0xe3a0_2000 | old, (cc << 28) | 0x03a0_2000 | new]
        .map(|n| arm7tdmi::decode_arm_bytes(&n.to_le_bytes()).unwrap());
    let code = [(0x100, ins[0]), (0x104, ins[1])];
    let a = RegisterAnalysis::<Arm7TdmiArm>::analyze(&code, at, &[r]).unwrap();
    let b =
        RegisterAnalysis::<Arm946EsArm>::analyze(&code.map(|(pc, i)| (pc, Armv4T(i))), at, &[r])
            .unwrap();
    let v = a.after(1, &r).unwrap();
    assert_eq!(Some(v), b.after(1, &r));
    origins(v)
}

fn movz(old: u32, new: u32, conditional: bool) -> Vec<u32> {
    use allegrex::{
        Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G,
        VfpuPrefixState,
    };
    let entry = AnalysisPoint::new(0, VfpuPrefixState::inactive());
    let words = [
        0x3402_0000 | old,
        if conditional {
            0x0105_100a
        } else {
            0x0100_100a
        },
    ];
    let code = std::array::from_fn::<_, 2, _>(|i| {
        (
            4 * i as u32,
            allegrex::decode_word(words[i], 4 * i as u32).unwrap(),
        )
    });
    let dest = G(R::V0);
    let t = G(R::T0);
    let f = RegisterAnalysis::<Allegrex>::analyze_with_inputs(
        &code,
        entry,
        &[dest, t, G(R::ZERO)],
        &[(t, new)],
    )
    .unwrap();
    origins(f.after(1, &dest).unwrap())
}

// Compare the converged values before and after ADDIU on two straight
// branch arms with separate slots. No caller state prunes either arm.
fn psx_join(left: usize, right: usize, d: i16) -> Vec<u32> {
    use program_analysis::{RegisterValue::*, verify_value_paths};
    use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A, Register as R};
    use typed_isa_core::PathAction;
    let add = |rs, immediate| I::Addiu {
        rt: R::T0,
        rs,
        immediate,
    };
    let mask = |immediate| I::Andi {
        rt: R::T0,
        rs: R::A0,
        immediate,
    };
    let choices = [
        add(R::ZERO, 0),
        add(R::ZERO, 1),
        add(R::ZERO, -1),
        add(R::ZERO, i16::MAX),
        add(R::ZERO, i16::MIN),
        add(R::A0, 0),
        add(R::A0, 1),
        add(R::A1, 0),
        add(R::A1, -1),
        mask(1),
        mask(0x8001),
        mask(0xffff),
        I::Addu {
            rd: R::T0,
            rs: R::A0,
            rt: R::A1,
        },
        mask(0),
    ];
    let code = [
        (
            0,
            I::Bne {
                rs: R::A2,
                rt: R::ZERO,
                target: 20,
            },
        ),
        (4, I::nop()),
        (8, choices[left].clone()),
        (12, I::J { target: 24 }),
        (16, I::nop()),
        (20, choices[right].clone()),
        (
            24,
            I::Addiu {
                rt: R::V0,
                rs: R::T0,
                immediate: d,
            },
        ),
        (28, I::Jr { rs: R::RA }),
        (32, I::nop()),
    ];
    let tracked = [R::ZERO, R::A0, R::A1, R::A2, R::T0, R::V0].map(Gpr);
    let observed = std::cell::Cell::new(None);
    verify_value_paths::<PsxR3000A, _, _>(&code, 0, &tracked, (), |step, _, before, after| {
        if step.index == 6 {
            observed.set(Some([before.get(&Gpr(R::T0)), after.get(&Gpr(R::V0))]));
        }
        Ok::<_, ()>(if step.index == 8 {
            PathAction::Exit
        } else {
            PathAction::Continue
        })
    })
    .unwrap();
    observed
        .get()
        .unwrap()
        .into_iter()
        .flat_map(|value| match value {
            Unknown => vec![0],
            Constant(x) => vec![1, x],
            EntryOffset { base, offset } => {
                let idx = match base {
                    Gpr(R::A0) => 0,
                    Gpr(R::A1) => 1,
                    _ => panic!("unexpected base {base:?}"),
                };
                vec![2, idx, offset as u32]
            }
            UnsignedRange { min, max } => vec![3, min, max],
        })
        .collect()
}

pub(super) fn compare(rows: &mut Rows) {
    for a in 0..14 {
        for b in 0..14 {
            for d in [i16::MIN, -1, 0, 1, i16::MAX] {
                rows.check(
                    "psx-join",
                    &[a as u32, b as u32, d as u32],
                    psx_join(a, b, d),
                );
            }
        }
    }
    let bytes = [0, 1, 0x7f, 0x80, 0xfe, 0xff];
    let words = [0, 1, 0x100, 0x1278, 0x1234, 0x8034, 0x7fff, 0xffff];
    for a in words {
        for b in words {
            for n in bytes {
                rows.check("v30-view", &[a, b, n], halves(a, b, n));
            }
        }
    }
    for old in [0, 1, 0xff00, 0x8000ffff, 0x7fffffff, 0x12345678, 0xffffffff] {
        for n in words {
            for width in [1, 2] {
                rows.check("dn-view", &[old, n, width], data(old, n, width));
            }
        }
    }
    for hi in bytes {
        for lo in bytes {
            for mode in 0..5 {
                rows.check(
                    "wdc-view",
                    &[hi, lo, mode],
                    known(wdc(hi as u8, lo as u8, mode)),
                );
            }
            for mask in 0..4 {
                for inc in [true, false] {
                    rows.check(
                        "pair",
                        &[hi, lo, mask, u32::from(inc)],
                        pairs(hi, lo, mask, inc),
                    );
                }
            }
            for cc in 0..15 {
                rows.check("arm-write", &[hi, lo, cc], arm(hi, lo, cc));
            }
            for pred in [false, true] {
                rows.check("movz", &[hi, lo, u32::from(pred)], movz(hi, lo, pred));
            }
        }
    }
}
