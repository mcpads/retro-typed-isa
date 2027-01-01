use super::{Rows, project};
use typed_isa_core::StaticSemantics;

pub(super) fn compare(rows: &mut Rows) {
    for id in 0..4 {
        let mut check = |word| {
            let v = match id {
                0 | 1 => nec(word, id),
                2 => ee(word),
                3 => psp(word),
                _ => unreachable!(),
            };
            rows.check("mips-state", &[id, word], v);
        };
        check(0x4200_0018);
        if id != 2 {
            check(0xc081_0000);
            check(0xe081_0000);
        }
        if id < 2 {
            check(0xd081_0000);
            check(0xf081_0000);
        }
        if id == 2 {
            check(0x4200_0039);
            check(0x4200_0038);
        }
        if id != 3 {
            check(0xc);
            check(0xd);
            check(0x4082_5800);
            check(0x4082_2000);
            if id < 2 {
                check(0x4082_6800);
                check(0x40a2_2000);
                check(0x40a2_a000);
            }
        }
        check(0x4600_1086);
        if id != 3 {
            for word in [0x4600_1085, 0x4600_1087, 0x4604_1080] {
                check(word);
            }
            check(if id == 2 { 0x4602_0084 } else { 0x4600_1084 });
        }
        if id < 2 {
            for word in [
                0x4600_10a1,
                0x4680_10a1,
                0x4600_108d,
                0x46a0_10a1,
                0x4620_10a0,
                0x4600_10a4,
            ] {
                check(word);
            }
        }
    }
    for code in [0, 1, 0xfffff] {
        for op in [0xc, 0xd] {
            let word = code << 6 | op;
            let fact = project(&psp_facts(word).location_accesses, |l| match l {
                allegrex::Location::SystemControl(reg) if reg.index() == 21 => Some(21),
                _ => None,
            });
            rows.check("psp-code", &[word], fact);
        }
    }
    for op in [0x4600_1085, 0x4600_1087, 0x4600_0032] {
        rows.check("psp-fpu", &[op], psp(op));
    }
}

fn nec(word: u32, id: u32) -> Vec<u32> {
    use vr4300::{
        AnalysisPoint, FpuState as F, ImplicitState, Location as L, Vr4300Fr0, Vr4300Fr1,
    };
    let bytes = word.to_be_bytes();
    let at = AnalysisPoint::new(0x1000);
    let f = if id == 0 {
        Vr4300Fr0::decode_with_semantics(&bytes, &at).unwrap().1
    } else {
        Vr4300Fr1::decode_with_semantics(&bytes, &at).unwrap().1
    };
    project(&f.location_accesses, |l| {
        Some(match l {
            L::Cp0(reg) => reg.index().into(),
            L::Implicit(ImplicitState::LoadLinkedReservation) => 32,
            L::Memory(_) => 33,
            L::GeneralRegister(r) if r.index() == 1 => 34,
            L::FpuState(F::ExceptionState) => 35,
            L::FpuState(F::RoundingMode) => 36,
            L::FpuState(F::Condition) => 37,
            _ => return None,
        })
    })
}

fn ee(word: u32) -> Vec<u32> {
    use r5900::{AnalysisPoint, FpuState as F, Location as L, R5900};
    let f = R5900::decode_with_semantics(&word.to_le_bytes(), &AnalysisPoint::new(0x1000))
        .unwrap()
        .1;
    project(&f.location_accesses, |l| {
        Some(match l {
            L::SystemControl(reg) => reg.index().into(),
            L::FpuState(F::ArithmeticFlags) => 35,
            L::FpuState(F::Condition) => 37,
            _ => return None,
        })
    })
}

fn psp_facts(word: u32) -> allegrex::InstructionSemantics {
    use allegrex::{Allegrex, AnalysisPoint, VfpuPrefixState};
    let at = AnalysisPoint::new(0x1000, VfpuPrefixState::inactive());
    Allegrex::decode_with_semantics(&word.to_le_bytes(), &at)
        .unwrap()
        .1
}

fn psp(word: u32) -> Vec<u32> {
    use allegrex::{FpuState as F, ImplicitState, Location as L};
    let f = psp_facts(word);
    project(&f.location_accesses, |l| {
        Some(match l {
            L::SystemControl(reg) => reg.index().into(),
            L::Implicit(ImplicitState::LoadLinkedReservation) => 32,
            L::Memory(_) => 33,
            L::GeneralRegister(r) if r.index() == 1 => 34,
            L::FpuState(F::ExceptionState) => 35,
            L::FpuState(F::RoundingMode) => 36,
            L::FpuState(F::Condition) => 37,
            _ => return None,
        })
    })
}
