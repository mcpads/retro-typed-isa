//! 6502 flag branches, SM83 JR and Z80 JP. Encode the polarity of each
//! decoded mnemonic independently from the flags reported as inputs.
use super::{Rows, target};
const PC: u16 = super::PC as u16;
use super::flags::{C, Expected, N, P, V, Z, reads};
use super::placement::{decode, transfer};
use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};
use w65c816::{AnalysisPoint, CodeLocation, CpuMode};

// The three profiles have distinct instruction and status types.
macro_rules! relative {
    ($cpu:ident, $name:expr, $accesses:expr, $expected:expr) => {{
        use $cpu::{Location::Status, Mnemonic::*, StatusLocation::*};
        let taken = match $name {
            Bpl => !N,
            Bmi => N,
            Bvc => !V,
            Bvs => V,
            Bcc => !C,
            Bcs => C,
            Bne => !Z,
            Beq => Z,
            other => panic!("expected a flag branch, got {other:?}"),
        };
        let inputs = reads($accesses, |flag| match flag {
            Status(Overflow) => 1,
            Status(Carry) => 2,
            Status(Zero) => 4,
            Status(Negative) => 8,
            other => panic!("unexpected branch input {other:?}"),
        });
        $expected.check(stringify!($cpu), taken, inputs);
    }};
}

fn mos(code: u8, d: i8, expected: Expected) {
    let bytes = [code, d as u8];
    let dest = target(d, 2, 1) as u16;
    let (op, facts) = decode::<rp2a03::Rp2A03>(&PC, &bytes);
    assert_eq!(op.operand(), rp2a03::Operand::Relative(d));
    relative!(rp2a03, op.mnemonic(), &facts.location_accesses, expected);
    transfer(facts.control_flow, dest, Some(PC + 2), None, None);

    macro_rules! wdc {
        ($cpu:ident, $mode:expr) => {{
            let at = |pc| AnalysisPoint::new(CodeLocation::new(3, pc), $mode);
            let (op, facts) = decode::<w65c816::$cpu>(&at(PC), &bytes);
            assert_eq!(op.operand, w65c816::Operand::Relative8(d));
            relative!(w65c816, op.mnemonic, &facts.location_accesses, expected);
            transfer(facts.control_flow, at(dest), Some(at(PC + 2)), None, None);
        }};
    }
    wdc!(W65C816M8X8, CpuMode::Emulation);
    wdc!(W65C816M8X8, CpuMode::NATIVE_M8_X8);
    wdc!(W65C816M8X16, CpuMode::NATIVE_M8_X16);
    wdc!(W65C816M16X8, CpuMode::NATIVE_M16_X8);
    wdc!(W65C816M16X16, CpuMode::NATIVE_M16_X16);

    use huc6280::{AnalysisPoint as At, HuC6280, Location, StatusLocation, TState};
    for t in [TState::Clear, TState::Set, TState::Unknown] {
        let (op, mut facts) = decode::<HuC6280>(&At::new(PC, t), &bytes);
        let access = LocationAccess {
            location: Location::Status(StatusLocation::MemoryOperation),
            kind: AccessKind::Write,
            occurrence: AccessOccurrence::Always,
        };
        assert!(facts.location_accesses.contains(&access));
        facts.location_accesses.retain(|a| *a != access);
        assert_eq!(op.operand(), huc6280::Operand::Relative(d));
        relative!(huc6280, op.mnemonic(), &facts.location_accesses, expected);
        transfer(
            facts.control_flow,
            At::new(dest, TState::Clear),
            Some(At::new(PC + 2, TState::Clear)),
            None,
            None,
        );
    }
}

fn jr(cc: u8, d: i8, expected: Expected) {
    use sm83::{
        Condition as Cond, Instruction::JumpRelativeIf, Location::Status, Sm83, StatusLocation::*,
    };
    let (op, facts) = decode::<Sm83>(&PC, &[0x20 | cc << 3, d as u8]);
    let dest = target(d, 2, 1) as u16;
    let JumpRelativeIf(cond, offset) = op else {
        panic!("expected JR cc,d")
    };
    assert_eq!(offset, d);
    let taken = match cond {
        Cond::Nz => !Z,
        Cond::Z => Z,
        Cond::Nc => !C,
        Cond::C => C,
    };
    let inputs = reads(&facts.location_accesses, |flag| match flag {
        Status(Carry) => 2,
        Status(Zero) => 4,
        other => panic!("unexpected SM83 input {other:?}"),
    });
    expected.check("SM83", taken, inputs);
    transfer(facts.control_flow, dest, Some(PC + 2), None, None);
}

fn jp(cc: u8, addr: u16, expected: Expected) {
    use z80::{Condition as Cond, Flag, Instruction::JpCond, Location, Z80};
    let [lo, hi] = addr.to_le_bytes();
    let (op, facts) = decode::<Z80>(&0, &[0xc2 | cc << 3, lo, hi]);
    let JpCond(cond, destination) = op else {
        panic!("expected JP cc,nn")
    };
    let taken = match cond {
        Cond::Nz => !Z,
        Cond::Z => Z,
        Cond::Nc => !C,
        Cond::C => C,
        Cond::Po => !P,
        Cond::Pe => P,
        Cond::P => !N,
        Cond::M => N,
    };
    assert_eq!(destination, addr);
    let bit = |flag| match flag {
        Flag::Carry => 2,
        Flag::Zero => 4,
        Flag::Sign => 8,
        Flag::ParityOverflow => 16,
        other => panic!("unexpected Z80 flag {other:?}"),
    };
    let inputs = reads(&facts.location_accesses, |loc| match loc {
        Location::Flag(f) => bit(*f),
        other => panic!("unexpected Z80 input {other:?}"),
    });
    expected.check("Z80", taken, inputs);
    let (flag, value) = cond.flag_test();
    for state in 0..32 {
        assert_eq!(
            (state & bit(flag) != 0) == value,
            expected.truth & (1 << state) != 0,
            "Z80 flag_test cc={cc} state={state}"
        );
    }
    transfer(facts.control_flow, addr, Some(3), None, None);
}

pub(super) fn compare(rows: &mut Rows) {
    for code in (0x10..=0xf0).step_by(0x20) {
        let expected = Expected::read(rows, "rel8", code);
        for d in i8::MIN..=i8::MAX {
            mos(code, d, expected);
        }
    }
    for cc in 0..8 {
        let expected = Expected::read(rows, "jp", cc);
        for addr in 0..=u16::MAX {
            jp(cc, addr, expected);
        }
        if cc < 4 {
            for d in i8::MIN..=i8::MAX {
                jr(cc, d, expected);
            }
        }
    }
}
