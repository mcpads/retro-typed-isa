use super::{Rows, project};
use m68000::{
    AddressRegisterLocation as A, AnalysisPoint, CodeLocation, ConditionCode as C, DataRegister,
    Location as L, Mc68000, MemoryAddress as M, PrivilegeMode,
};
use typed_isa_core::StaticSemantics;

pub(super) fn compare(rows: &mut Rows) {
    let observe = |sup: bool, op: u16, ext: u16| {
        let pc = AnalysisPoint::new(
            CodeLocation::new(0x2000),
            if sup {
                PrivilegeMode::Supervisor
            } else {
                PrivilegeMode::User
            },
        );
        let word = u32::from(op) << 16 | u32::from(ext);
        Mc68000::decode_with_semantics(&word.to_be_bytes(), &pc)
            .unwrap()
            .1
            .location_accesses
    };
    for sup in [false, true] {
        let mut frame = |op, ext| {
            rows.check(
                "mc68-frame",
                &[u32::from(sup), u32::from(op), u32::from(ext)],
                project(&observe(sup, op, ext), role),
            )
        };
        for (op, ext) in [
            (0x4e75, 0),
            (0x4e77, 0),
            (0x4e76, 0),
            (0x4e43, 0),
            (0x4e70, 0),
            (0x4e72, 0x2000),
            (0x4e73, 0),
            (0x46fc, 0x2000),
        ] {
            frame(op, ext);
        }
        for op in [0x80fc, 0x81fc] {
            for ext in [0, 1, 0x7fff, 0x8000, 0xffff] {
                frame(op, ext);
            }
        }
        frame(0x41bc, 0xffff);
        frame(0x41bc, 0x7fff);
    }
    for cc in 0..16 {
        let op = 0x50c8 | cc << 8;
        rows.check(
            "mc68-db",
            &[u32::from(op)],
            project(&observe(true, op, 0xfffe), role),
        );
    }
    for op in [
        0xc101, 0x8101, 0x4800, 0xd101, 0x9101, 0x4000, 0xe260, 0xe268, 0xe270, 0xe278,
    ] {
        rows.check(
            "mc68-flags",
            &[u32::from(op)],
            project(&observe(true, op, 0), |l| match l {
                L::DataRegister { .. } => None,
                _ => role(l),
            }),
        );
    }
}
fn role(l: &L) -> Option<u32> {
    Some(match *l {
        L::ConditionCode(c) => match c {
            C::Extend => 0,
            C::Negative => 1,
            C::Zero => 2,
            C::Overflow => 3,
            C::Carry => 4,
        },
        L::DataRegister {
            register: DataRegister::D0,
            byte_len: 2,
        } => 5,
        L::StatusRegister => 6,
        L::ConditionCodeRegister => 7,
        L::AddressRegister(A::UserStackPointer) => 8,
        L::AddressRegister(A::SupervisorStackPointer) => 9,
        L::Memory(m) => match (m.address, m.element_byte_len, m.element_count) {
            (M::StackFrame(A::SupervisorStackPointer), 6, 1) => 10,
            (M::Postincrement(_), 4, 1) => 11,
            (M::Postincrement(_), 6, 1) => 12,
            (M::Absolute(a), 4, 1) if a % 4 == 0 => 16 + a / 4,
            _ => panic!("unrecognized 68000 memory {m:?}"),
        },
        L::ExternalReset => 13,
        L::DataRegister {
            register: DataRegister::D0,
            byte_len: 4,
        } => 14,
        _ => panic!("unrecognized 68000 access {l:?}"),
    })
}
