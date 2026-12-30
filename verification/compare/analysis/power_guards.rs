//! IBM Gekko BC, CMPI and CMPLI. Enumerate the legal BO classes by
//! literals and submit placed instruction words to both CPU profiles.
use super::Rows;
use powerpc_gekko_750cl::{
    AnalysisPoint, ConditionRegisterBit, GeneralRegister, Instruction, Location as L, PowerPc750Cl,
    PowerPcGekko, SpecialPurposeRegister as Spr,
};
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    guarded::GuardedProfile,
    memory::{Image, Policy},
};
use typed_isa_core::TypedIsa;

fn run<S>(rows: &mut Rows, cpu: u32)
where
    S: GuardedProfile<Location = L, AnalysisPoint = AnalysisPoint>
        + TypedIsa<CodeLocation = u32, Instruction = Instruction>,
    S::SemanticError: std::fmt::Debug,
{
    let gpr = |n| L::GeneralRegister(GeneralRegister::new(n).unwrap());
    let ctr = L::SpecialPurposeRegister(Spr::Count);
    let xer = L::SpecialPurposeRegister(Spr::Xer);
    let policy = Policy {
        writable: &[ByteSpan::new(0x2000, 3).unwrap()],
        ..Policy::default()
    };
    let at = AnalysisPoint::new(0x1000);
    for (cr, hint) in [(0, 0), (6, 1)] {
        for (cmp, value, so, position) in [
            (0x2c03_7fff, 0x8000_0000, 0, 0),
            (0x2803_7fff, 0x8000_0000, 1, 0),
            (0x2c03_ffff, 0, 0, 1),
            (0x2803_ffff, 0, 1, 1),
            (0x2c03_ffff, u32::MAX, 1, 2),
            (0x2803_ffff, u32::MAX, 0, 2),
            (0x2803_ffff, 0xffff, 1, 3),
            (0x2c03_0000, 0, 0, 3),
        ] {
            let cmp = cmp | (cr << 23);
            let bi = cr * 4 + position;
            let bit = L::ConditionBit(ConditionRegisterBit::new(bi as u8).unwrap());
            let tracked = [gpr(3), gpr(6), ctr, xer, bit];
            for count in [0, 1, 2] {
                let seed = [
                    (gpr(3), value),
                    (gpr(6), 0x2000),
                    (ctr, count),
                    (xer, so << 31),
                ];
                for options in [0, 8, 16, 2, 10, 18, 4, 12] {
                    let bc = 0x4000_0008 | ((options | hint) << 21) | (bi << 16);
                    // STW r5,0(r6) on the sequential arm, then NOP.
                    let body = [
                        (0x1000, cmp),
                        (0x1004, bc),
                        (0x1008, 0x90a6_0000),
                        (0x100c, 0x6000_0000),
                    ]
                    .map(|(pc, raw): (u32, u32)| {
                        let bytes = raw.to_be_bytes();
                        let ins = S::decode_one(&bytes, &pc).unwrap().into_instruction();
                        assert_eq!(S::encode_one(&ins, &pc).unwrap().as_slice(), bytes);
                        (pc, ins)
                    });
                    let base =
                        RegisterAnalysis::<S>::analyze_with_inputs(&body, at, &tracked, &seed)
                            .unwrap();
                    let g = base.guarded();
                    let ok = g.verify_memory(&policy).is_ok();
                    assert_eq!(g.certificate().check(&base, &policy).is_ok(), ok);
                    let image = Image::<S>::new(&body).prepare().unwrap();
                    assert_eq!(
                        image.verify_guarded(at, &tracked, &seed, &policy).is_ok(),
                        ok
                    );
                    let selected = g.values_before(1, &bit).unwrap();
                    let counter = g.values_after(1, &ctr).unwrap();
                    assert_eq!((selected.len(), counter.len()), (1, 1));
                    rows.check(
                        "power-branch",
                        &[cpu, cmp, bc, value, so, count],
                        [
                            u32::from(g.flags_before(1).unwrap()),
                            selected[0],
                            counter[0],
                            u32::from(g.branch_taken(1).unwrap()),
                            u32::from(g.reachable(2)),
                            u32::from(ok),
                        ],
                    );
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    run::<PowerPcGekko>(rows, 0);
    run::<PowerPc750Cl>(rows, 1);
}
