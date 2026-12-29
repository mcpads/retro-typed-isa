//! Decode the instruction bytes before asking the public graph queries.
use super::Rows;
use program_analysis::{
    RegisterAnalysis,
    guarded::GuardedAnalysis,
    memory::{MemoryProfile, Policy},
};
use std::hash::Hash;
use typed_isa_core::LocatedPoint;

fn observe<S: MemoryProfile>(a: &GuardedAnalysis<'_, S>, i: usize, last: u32) -> [u32; 4]
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    [
        a.branch_taken(i).unwrap().into(),
        a.reachable(i + 1).into(),
        a.reachable(i + 2).into(),
        last,
    ]
}

fn cp(a: u8, b: u8, cpu: u8, cc: u8) -> [u32; 4] {
    let jump = [0xc2 + 8 * cc, 16, 0];
    let bytes = [
        (0, &[0xfe, b][..]),
        (2, &jump),
        (5, &[if cpu == 0 { 0x32 } else { 0xea }, 0, 128]),
        (16, &[0]),
    ];
    if cpu == 0 {
        let r = z80::Location::ByteRegister(z80::ByteRegister::A);
        let code = bytes.map(|(pc, x)| (pc, z80::decode_bytes(x).unwrap().into_instruction()));
        let base =
            RegisterAnalysis::<z80::Z80>::analyze_with_inputs(&code, 0, &[r], &[(r, a.into())])
                .unwrap();
        let facts = base.guarded();
        observe(
            &facts,
            1,
            facts.verify_memory(&Policy::default()).is_ok().into(),
        )
    } else {
        let r = sm83::Location::Register(sm83::ByteRegister::A);
        let code = bytes.map(|(pc, x)| (pc, sm83::decode_bytes(x).unwrap().into_instruction()));
        let base =
            RegisterAnalysis::<sm83::Sm83>::analyze_with_inputs(&code, 0, &[r], &[(r, a.into())])
                .unwrap();
        let facts = base.guarded();
        observe(
            &facts,
            1,
            facts.verify_memory(&Policy::default()).is_ok().into(),
        )
    }
}

fn dbcc(cc: u8, imm: u8, old: u32) -> [u32; 4] {
    use m68000::{AnalysisPoint, CodeLocation as Pc, Mc68000, PrivilegeMode};
    let r = m68000::Location::DataRegister {
        register: m68000::DataRegister::D0,
        byte_len: 4,
    };
    let decode = |pc, x: &[u8]| (Pc::new(pc), m68000::decode_bytes(x).unwrap().instruction);
    let code = [
        decode(0, &[0x72, imm]),
        decode(2, &[0x50 + cc, 0xc8, 0, 6]),
        decode(6, &[0x4e, 0x71]),
        decode(10, &[0x4e, 0x71]),
    ];
    let base = RegisterAnalysis::<Mc68000>::analyze_with_inputs(
        &code,
        AnalysisPoint::new(Pc::new(0), PrivilegeMode::Supervisor),
        &[r],
        &[(r, old)],
    )
    .unwrap();
    let facts = base.guarded();
    let [value] = facts.values_after(1, &r).unwrap()[..] else {
        panic!("counter must be unique")
    };
    observe(&facts, 1, value)
}

pub(super) fn compare(rows: &mut Rows) {
    for a in [0, 1, 127, 128, 255] {
        for b in [0, 128] {
            for cpu in [0, 1] {
                for cc in 0..if cpu == 0 { 8 } else { 4 } {
                    rows.check("cpJump", &[a, b, cpu, cc].map(u32::from), cp(a, b, cpu, cc));
                }
            }
        }
    }
    let r = z80::Location::ByteRegister(z80::ByteRegister::B);
    for old in [0, 1, 2, 255] {
        let code = [
            (0, z80::decode_bytes(&[0x10, 2]).unwrap().into_instruction()),
            (2, z80::Instruction::Nop),
            (4, z80::Instruction::Nop),
        ];
        let base =
            RegisterAnalysis::<z80::Z80>::analyze_with_inputs(&code, 0, &[r], &[(r, old)]).unwrap();
        let facts = base.guarded();
        let [value] = facts.values_after(0, &r).unwrap()[..] else {
            panic!("counter must be unique")
        };
        rows.check("djnz", &[old], observe(&facts, 0, value));
    }
    for cc in [6, 7] {
        for imm in [0, 1] {
            for old in [0x12340000, 0x12340001, 0x1234ffff] {
                rows.check("dbcc", &[cc.into(), imm.into(), old], dbcc(cc, imm, old));
            }
        }
    }
}
