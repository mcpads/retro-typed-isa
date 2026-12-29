//! Independently enumerate raw producer, consumer and slot fields.
//! Check the observations in the graph, not only the instruction pair.
use super::Rows;
use program_analysis::RegisterAnalysis;

const BRANCHES: [u8; 8] = [0x10, 0x30, 0x50, 0x70, 0x90, 0xb0, 0xd0, 0xf0];

fn load(compare: u8) -> u8 {
    match compare {
        0xc9 => 0xa9,
        0xe0 => 0xa2,
        0xc0 => 0xa0,
        _ => unreachable!(),
    }
}

macro_rules! mos {
    ($cpu:ty, $at:expr, $code:expr, $reg:expr) => {{
        use StatusLocation::{Carry, Negative, Overflow, Zero};
        let reg = Location::Register($reg);
        let [n, z, c, v] = [Negative, Zero, Carry, Overflow].map(Location::Status);
        let tracked = [reg, n.clone(), z.clone(), c.clone(), v.clone()];
        let q = RegisterAnalysis::<$cpu>::analyze(&$code, $at, &tracked).unwrap();
        let read = |l| q.before(3, l).unwrap().constant.unwrap();
        assert_eq!(read(&v), 0, "compare must preserve CLV");
        [
            read(&n),
            read(&z),
            read(&c),
            u32::from(q.branch_taken(3).unwrap()),
        ]
    }};
}

fn rp(compare: u8, branch: u8, a: u8, b: u8) -> [u32; 4] {
    use rp2a03::{Location, RegisterLocation::*, Rp2A03, StatusLocation, decode_bytes};
    let reg = match compare {
        0xc9 => Accumulator,
        0xe0 => X,
        0xc0 => Y,
        _ => unreachable!(),
    };
    let code = [
        (0, decode_bytes(&[0xb8]).unwrap()),
        (1, decode_bytes(&[load(compare), a]).unwrap()),
        (3, decode_bytes(&[compare, b]).unwrap()),
        (5, decode_bytes(&[branch, 4]).unwrap()),
    ];
    mos!(Rp2A03, 0, code, reg)
}

fn wdc(width: u32, compare: u8, branch: u8, a: u16, b: u16, expected: &[u32]) {
    use w65c816::{
        AccumulatorView::*, AnalysisPoint, CodeLocation, CpuMode, Location, RegisterLocation::*,
        StatusLocation, Width::*, decode_bytes,
    };
    let w = if width == 8 { Eight } else { Sixteen };
    let reg = match compare {
        0xc9 => Accumulator(if w == Eight { Low } else { Full }),
        0xe0 => X(w),
        0xc0 => Y(w),
        _ => unreachable!(),
    };
    let bytes = |op, value: u16| {
        let [lo, hi] = value.to_le_bytes();
        [op, lo, hi]
    };
    let pc = |off| CodeLocation::new(3, off);
    let len = 1 + (width / 8) as u16;
    macro_rules! mode {
        ($cpu:ident, $mode:expr) => {{
            let mode = $mode;
            let decode = |raw: &[u8]| decode_bytes(raw, mode.widths()).unwrap().instruction;
            let code = [
                (pc(0), decode(&[0xb8])),
                (pc(1), decode(&bytes(load(compare), a)[..usize::from(len)])),
                (pc(1 + len), decode(&bytes(compare, b)[..usize::from(len)])),
                (pc(1 + 2 * len), decode(&[branch, 4])),
            ];
            let at = AnalysisPoint::new(pc(0), mode);
            assert_eq!(
                mos!(w65c816::$cpu, at, code, reg),
                expected,
                "{mode:?} op {compare:x} branch {branch:x} {a:x} - {b:x}"
            );
        }};
    }
    if width == 8 {
        mode!(W65C816M8X8, CpuMode::Emulation);
        mode!(W65C816M8X8, CpuMode::NATIVE_M8_X8);
    } else {
        mode!(W65C816M16X16, CpuMode::NATIVE_M16_X16);
    }
    if (compare == 0xc9) == (width == 8) {
        mode!(W65C816M8X16, CpuMode::NATIVE_M8_X16);
    } else {
        mode!(W65C816M16X8, CpuMode::NATIVE_M16_X8);
    }
}

fn mos_cases(rows: &mut Rows) {
    for a in 0..=u8::MAX {
        for b in 0..=u8::MAX {
            rows.check(
                "rpCmp",
                &[8, 0xc9, 0x90, a.into(), b.into()],
                rp(0xc9, 0x90, a, b),
            );
        }
    }
    for width in [8, 16] {
        let h = 1u16 << (width - 1);
        let edges = [0, 1, 2, h - 1, h, h + 1, h + (h - 1)];
        for cmp in [0xc9u8, 0xe0, 0xc0] {
            for op in BRANCHES {
                for a in edges {
                    for b in edges {
                        let args = [width, cmp.into(), op.into(), a.into(), b.into()];
                        let expected = rows.expected("mosCompare", &args);
                        if width == 8 {
                            assert_eq!(rp(cmp, op, a as u8, b as u8), expected[..], "{args:?}");
                        }
                        wdc(width, cmp, op, a, b, &expected);
                    }
                }
            }
        }
    }
}

fn superh(x: u32, y: u32, word: u16, op: u8, expected: &[u32]) {
    let branch = u16::from_be_bytes([op, 1]);
    let delayed = matches!(op, 0x8d | 0x8f);
    // BT/S executes CLRT, BF/S executes SETT.
    let slot = if op == 0x8d { 0x0008 } else { 0x0018 };
    macro_rules! observe {
        ($cpu:ty, $at:expr, $decode:expr, $r0:expr, $r1:expr) => {{
            let t = Location::SrField(SrField::T);
            let input = [($r0, x), ($r1, y)];
            let code = [(0, $decode(word)), (2, $decode(branch)), (4, $decode(slot))];
            let q = RegisterAnalysis::<$cpu>::analyze_with_inputs(
                &code[..if delayed { 3 } else { 2 }],
                $at,
                &[input[0].0, input[1].0, t],
                &input,
            )
            .unwrap();
            let pre = q.before(1, &t).unwrap().constant.unwrap();
            let post = q
                .after(if delayed { 2 } else { 1 }, &t)
                .unwrap()
                .constant
                .unwrap();
            assert_eq!(
                [pre, u32::from(q.branch_taken(1).unwrap()), post],
                expected,
                "{} {word:04x} branch {op:02x} R0={x:08x}, R1={y:08x}",
                stringify!($cpu)
            );
        }};
    }
    {
        use sh2::{Location, Register, Sh2, SrField};
        let decode = |raw: u16| sh2::decode_bytes(&raw.to_be_bytes()).unwrap();
        observe!(
            Sh2,
            0,
            decode,
            Location::Register(Register::R0),
            Location::Register(Register::R1)
        );
    }
    {
        use sh4::{
            AnalysisPoint, BankedRegister, FloatBank, GeneralRegisterBank, GeneralRegisterLocation,
            Location, Register, Sh4Profile, SrField,
        };
        macro_rules! sh4 {
            ($cpu:ty, $bank:ident, $reg:ident) => {{
                let at = AnalysisPoint::for_profile::<$cpu>(
                    0,
                    GeneralRegisterBank::$bank,
                    FloatBank::Primary,
                );
                // Declare physical storage independently of the bank resolver.
                let reg = |r| Location::General(GeneralRegisterLocation::$bank(r));
                let decode =
                    |raw: u16| sh4::decode_bytes(&raw.to_le_bytes(), <$cpu>::FPSCR).unwrap();
                observe!($cpu, at, decode, reg($reg::R0), reg($reg::R1));
            }};
        }
        sh4!(sh4::Sh4Pr0Sz0, Primary, Register);
        sh4!(sh4::Sh4Pr0Sz1, Banked, BankedRegister);
        sh4!(sh4::Sh4Pr1Sz0, Primary, Register);
        sh4!(sh4::Sh4Pr1Sz1, Banked, BankedRegister);
    }
}

pub(super) fn compare(rows: &mut Rows) {
    mos_cases(rows);
    let words = [
        0,
        1,
        127,
        128,
        255,
        0x7fff_ffff,
        0x8000_0000,
        0xffff_ff80,
        0xffff_ffff,
        0x1122_3344,
        0x4433_2211,
        0x11aa_bbcc,
        0xaa22_bbcc,
        0xaabb_33cc,
        0xaabb_cc44,
    ];
    for x in words {
        for y in words {
            let imm = u16::from(y as u8);
            for w in [
                0x3010,
                0x3013,
                0x3017,
                0x3016,
                0x3012,
                0x4015,
                0x4011,
                0x201c,
                0x8800 | imm,
                0x2018,
                0xc800 | imm,
                0x0018,
                0x0008,
            ] {
                for op in [0x89u8, 0x8b, 0x8d, 0x8f] {
                    let expected = rows.expected("shCompare", &[x, y, w.into(), op.into()]);
                    superh(x, y, w, op, &expected);
                }
            }
        }
    }
}
