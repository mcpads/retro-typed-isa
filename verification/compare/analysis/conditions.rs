//! M68000PRM CMPI, table 3-19 and Zilog UM0080 CP, JP cc,nn.
//! Decode a real producer and query all conditions at its successor.
use super::Rows;
use program_analysis::RegisterAnalysis;

fn answer(value: Option<bool>) -> u32 {
    value.map_or(2, u32::from)
}

fn motorola(a: u8, b: u8, mask: u8) -> [u32; 16] {
    use m68000::{
        AnalysisPoint, CodeLocation, Condition::*, ConditionCode as F, DataRegister::D0,
        Location as L, Mc68000, PrivilegeMode,
    };
    let at = AnalysisPoint::new(CodeLocation::new(0x2000), PrivilegeMode::Supervisor);
    // MOVEQ #a,D0 / CMPI.B #b,D0 / NOP
    let bytes = [0x70, a, 0x0c, 0, 0, b, 0x4e, 0x71];
    let code: Vec<_> = m68000::verify_placed_program(&bytes, at.location)
        .unwrap()
        .into_iter()
        .map(|s| (s.location, s.instruction))
        .collect();
    let d0 = L::DataRegister {
        register: D0,
        byte_len: 4,
    };
    let mut tracked = vec![d0];
    for (flag, k) in [
        (F::Negative, 8),
        (F::Zero, 4),
        (F::Carry, 2),
        (F::Overflow, 1),
    ] {
        if mask & k != 0 {
            tracked.push(L::ConditionCode(flag));
        }
    }
    let q = RegisterAnalysis::<Mc68000>::analyze(&code, at, &tracked).unwrap();
    assert_eq!(
        q.before(2, &d0).unwrap().constant,
        Some(a as i8 as i32 as u32)
    );
    [
        True,
        False,
        High,
        LowOrSame,
        CarryClear,
        CarrySet,
        NotEqual,
        Equal,
        OverflowClear,
        OverflowSet,
        Plus,
        Minus,
        GreaterOrEqual,
        LessThan,
        GreaterThan,
        LessOrEqual,
    ]
    .map(|cc| answer(q.condition_before(2, cc)))
}

fn zilog(a: u8, b: u8, mask: u8) -> [u32; 8] {
    use z80::{ByteRegister, Condition::*, Flag as F, Location as L, Z80};
    // LD A,a / CP b / NOP
    let inst = z80::verify_placed_program(&[0x3e, a, 0xfe, b, 0], 0x2000).unwrap();
    let [load, cp, nop] = inst.as_slice() else {
        panic!("expected three Z80 instructions")
    };
    let code = [(0x2000, *load), (0x2002, *cp), (0x2004, *nop)];
    let acc = L::ByteRegister(ByteRegister::A);
    let mut tracked = vec![acc];
    for (flag, k) in [
        (F::Sign, 8),
        (F::Zero, 4),
        (F::Carry, 2),
        (F::ParityOverflow, 1),
    ] {
        if mask & k != 0 {
            tracked.push(L::Flag(flag));
        }
    }
    let q = RegisterAnalysis::<Z80>::analyze(&code, 0x2000, &tracked).unwrap();
    assert_eq!(q.before(2, &acc).unwrap().constant, Some(a.into()));
    [Nz, Z, Nc, C, Po, Pe, P, M].map(|cc| answer(q.condition_before(2, cc)))
}

fn decisions(a: u8, b: u8, mask: u8) -> impl Iterator<Item = u32> {
    motorola(a, b, mask).into_iter().chain(zilog(a, b, mask))
}

pub(super) fn compare(rows: &mut Rows) {
    for a in 0..=u8::MAX {
        for b in 0..=u8::MAX {
            rows.check("compare8", &[a.into(), b.into()], decisions(a, b, 15));
        }
    }
    let edges = [0, 1, 127, 128, 255];
    for a in edges {
        for b in edges {
            for mask in 0..15 {
                rows.check(
                    "partial8",
                    &[a.into(), b.into(), mask.into()],
                    decisions(a, b, mask),
                );
            }
        }
    }
}
