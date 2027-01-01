use super::{Rows, project};
use typed_isa_core::StaticSemantics;

pub(super) fn w65c816(rows: &mut Rows) {
    for mode in 0..5 {
        for op in [
            0x4c, 0x6c, 0x7c, 0x5c, 0xdc, 0x20, 0xfc, 0x22, 0x60, 0x6b, 0, 2, 0x40, 0xfb,
        ] {
            rows.check("wdc-bank", &[mode, op], wdc(mode, op as u8));
        }
    }
}

pub(super) fn rp2a03(rows: &mut Rows) {
    for op in [0, 8, 0x28, 0x40, 0x69, 0xe9, 0x2a, 0x0a] {
        rows.check("ricoh-p", &[op], ricoh(op as u8));
    }
}

pub(super) fn huc6280(rows: &mut Rows) {
    for state in 0..3 {
        for op in [0x69, 0x29, 0x49, 0x09, 0xe9] {
            rows.check("hudson-t", &[state, op], hudson(state, op as u8));
        }
    }
}

pub(super) fn sm83(rows: &mut Rows) {
    for op in [
        0xc4, 0xc0, 0xcc, 0xc8, 0xd4, 0xd0, 0xdc, 0xd8, 0xcd, 0xc9, 0xd9, 0x76, 0xf3, 0xfb, 0x17,
        0x07, 0x3f,
    ] {
        rows.check("sm83-sp", &[op], sharp(op as u8));
    }
}

fn wdc(mode: u32, op: u8) -> Vec<u32> {
    use w65c816::{
        AnalysisPoint, CodeLocation, CpuMode as C, Location as L, RegisterLocation as R,
        StatusLocation as S, W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16,
    };
    let point = |m| AnalysisPoint::new(CodeLocation::new(0x83, 0x8012), m);
    let bytes = [op, 0x30, 0x90, 0x92];
    let (_, sem) = match mode {
        0 => W65C816M16X16::decode_with_semantics(&bytes, &point(C::NATIVE_M16_X16)),
        1 => W65C816M8X16::decode_with_semantics(&bytes, &point(C::NATIVE_M8_X16)),
        2 => W65C816M16X8::decode_with_semantics(&bytes, &point(C::NATIVE_M16_X8)),
        3 => W65C816M8X8::decode_with_semantics(&bytes, &point(C::NATIVE_M8_X8)),
        4 => W65C816M8X8::decode_with_semantics(&bytes, &point(C::Emulation)),
        _ => unreachable!(),
    }
    .unwrap();
    project(&sem.location_accesses, |loc| {
        Some(match loc {
            L::Register(R::ProgramBank) => 0,
            L::Register(R::StackPointer) => 1,
            L::Status(S::Carry) => 2,
            L::Status(S::Emulation) => 3,
            L::Register(R::XHigh) => 4,
            L::Register(R::YHigh) => 5,
            _ => return None,
        })
    })
}

fn ricoh(op: u8) -> Vec<u32> {
    use rp2a03::{Location as L, RegisterLocation, Rp2A03, StatusLocation as S};
    let (_, sem) = Rp2A03::decode_with_semantics(&[op, 0x41], &0x8123).unwrap();
    project(&sem.location_accesses, |loc| {
        Some(match loc {
            L::Status(S::Negative) => 0,
            L::Status(S::Overflow) => 1,
            L::Status(S::Decimal) => 2,
            L::Status(S::InterruptDisable) => 3,
            L::Status(S::Zero) => 4,
            L::Status(S::Carry) => 5,
            L::Register(RegisterLocation::StackPointer) => 6,
            _ => return None,
        })
    })
}

fn hudson(state: u32, op: u8) -> Vec<u32> {
    use huc6280::{
        AnalysisPoint, HuC6280, IndexRegister, Location as L, MemoryAddress, RegisterLocation as R,
        StatusLocation as S, TState,
    };
    let t = [TState::Clear, TState::Set, TState::Unknown][state as usize];
    let (_, sem) =
        HuC6280::decode_with_semantics(&[op, 0x41], &AnalysisPoint::new(0x8123, t)).unwrap();
    project(&sem.location_accesses, |loc| {
        Some(match loc {
            L::Register(R::Accumulator) => 0,
            L::Register(R::X) => 1,
            L::Memory(m) => {
                assert_eq!(
                    m.address,
                    MemoryAddress::ZeroPage {
                        base: 0,
                        index: Some(IndexRegister::X)
                    }
                );
                assert_eq!(m.byte_len, 1);
                2
            }
            L::Status(S::MemoryOperation) => 3,
            L::Status(S::Decimal) => 4,
            L::Status(S::Carry) => 5,
            L::Status(S::Overflow) => 6,
            L::Status(S::Negative) => 7,
            L::Status(S::Zero) => 8,
            _ => return None,
        })
    })
}

fn sharp(op: u8) -> Vec<u32> {
    use sm83::{Location as L, MemoryAddress as M, Sm83, StatusLocation as S};
    let (_, sem) = Sm83::decode_with_semantics(&[op, 0x60, 0x18], &0x150).unwrap();
    project(&sem.location_accesses, |loc| {
        Some(match loc {
            L::StackPointer => 0,
            L::Memory(M::StackRelative(-1)) => 1,
            L::Memory(M::StackRelative(-2)) => 2,
            L::Memory(M::Stack) => 3,
            L::Memory(M::StackRelative(1)) => 4,
            L::Status(S::Zero) => 5,
            L::Status(S::Subtract) => 6,
            L::Status(S::HalfCarry) => 7,
            L::Status(S::Carry) => 8,
            L::InterruptMasterEnable => 9,
            L::InterruptEnablePending => 10,
            _ => return None,
        })
    })
}
