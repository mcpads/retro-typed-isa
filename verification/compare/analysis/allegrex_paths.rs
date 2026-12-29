//! MIPS32 conditional branches and branch-likely forms. The slot either
//! reads the link or replaces the register used by the owner's predicate.
use super::Rows;
use allegrex::{
    Allegrex, AnalysisPoint, GeneralRegister as R, Location::GeneralRegister as G, VfpuPrefixState,
    decode_word,
};
use program_analysis::{
    RegisterAnalysis,
    guarded::ScratchError,
    memory::{CertificateError, Policy},
};

const PC: u32 = 0x0880_0000;
const LINK: u32 = PC + 8;

// Upper halfwords for rs=a0, rt=a1 on BEQ/BNE. REGIMM selects the
// sign, link and likely variants in rt, not the primary opcode.
const BRANCHES: [[u32; 2]; 8] = [
    [0x1085, 0x5085], // BEQ
    [0x1485, 0x5485], // BNE
    [0x0480, 0x0482], // BLTZ
    [0x0481, 0x0483], // BGEZ
    [0x1880, 0x5880], // BLEZ
    [0x1c80, 0x5c80], // BGTZ
    [0x0490, 0x0492], // BLTZAL
    [0x0491, 0x0493], // BGEZAL
];

fn mask(values: Option<Vec<u32>>) -> u32 {
    let Some(values) = values else { return 8 };
    assert!(!values.is_empty() && values.windows(2).all(|w| w[0] < w[1]));
    values
        .into_iter()
        .map(|v| match v {
            9 => 1,
            42 => 2,
            LINK => 4,
            _ => panic!("unexpected register value {v:#x}"),
        })
        .sum()
}

fn observe(branch: u32, target: bool, sample: Option<u32>, slot: u32) -> Vec<u32> {
    // JR s0 and its NOP terminate each internal arm. Keep the inventory
    // reversed to distinguish source indices from graph discovery order.
    let words = [branch, slot, 0x0200_0008, 0, 0x0200_0008, 0];
    let code = words[..if target { 6 } else { 4 }]
        .iter()
        .enumerate()
        .rev()
        .map(|(i, &word)| {
            let pc = PC + 4 * i as u32;
            (pc, decode_word(word, pc).unwrap())
        })
        .collect::<Vec<_>>();
    let mut inputs = vec![(G(R::A1), 1), (G(R::V0), 9), (G(R::RA), 42)];
    if let Some(v) = sample {
        inputs.push((G(R::A0), v));
    }
    let base = RegisterAnalysis::<Allegrex>::analyze_with_inputs(
        &code,
        AnalysisPoint::new(PC, VfpuPrefixState::inactive()),
        &[G(R::A0), G(R::A1), G(R::V0), G(R::RA)],
        &inputs,
    )
    .unwrap();
    let graph = base.graph();
    let index =
        |pc| (0..code.len()).find(|&i| graph.input_index(i).is_some_and(|j| code[j].0 == pc));
    let owner = index(PC).unwrap();
    let delay = index(PC + 4).unwrap();
    assert_eq!(graph.slot_owner(delay), Some(owner));
    let g = base.guarded();
    let mut out = vec![g.branch_taken(owner).map_or(2, u32::from)];
    assert_eq!(g.branch_taken(delay), None);
    let mut cert = g.certificate();
    let decisions = cert.states[delay].iter().fold(0, |mask, state| {
        mask | match state.pending {
            Some(false) => 1,
            Some(true) => 2,
            None => 3,
        }
    });
    out.push(decisions);
    if g.reachable(delay) {
        out.extend([
            1,
            mask(g.values_before(delay, &G(R::V0))),
            mask(g.values_before(delay, &G(R::RA))),
            mask(g.values_after(delay, &G(R::RA))),
            mask(g.values_after(delay, &G(R::V0))),
        ]);
        if slot == 0x3404_0001 {
            assert_eq!(g.values_after(delay, &G(R::A0)), Some(vec![1]));
        }
    } else {
        out.extend([0; 5]);
    }
    for pc in [PC + 8, PC + 16] {
        if let Some(i) = index(pc).filter(|&i| g.reachable(i)) {
            out.extend([
                1,
                mask(g.values_before(i, &G(R::RA))),
                mask(g.values_before(i, &G(R::V0))),
            ]);
        } else {
            out.extend([0; 3]);
        }
    }

    // Overwriting a0 changes the original comparison. Explicit output
    // permission can grant that change but cannot split an owner and slot.
    let fragment = [decode_word(0x3404_0001, PC).unwrap()];
    let scratch = |i, outputs: &[allegrex::Location]| {
        base.verify_scratch_before(i, &fragment, outputs, |_, _| true)
    };
    assert_eq!(scratch(owner, &[]), Err(ScratchError::Live(0, G(R::A0))));
    scratch(owner, &[G(R::A0)]).unwrap();
    assert_eq!(
        scratch(delay, &[G(R::A0)]),
        Err(ScratchError::DelaySlot(delay))
    );

    let policy = Policy::default();
    cert.check(&base, &policy).unwrap();
    cert.states[delay].clear();
    let lost = match cert.check(&base, &policy) {
        Ok(()) => 1,
        Err(CertificateError::MissingSuccessor { input, successor }) => {
            assert_eq!((code[input].0, code[successor].0), (PC, PC + 4));
            0
        }
        Err(e) => panic!("unexpected slot deletion error {e}"),
    };
    out.push(lost);
    out
}

pub(super) fn compare(rows: &mut Rows) {
    let samples = [0, 1, 0x7fff_ffff, 0x8000_0000, u32::MAX].map(Some);
    for (op, variants) in BRANCHES.into_iter().enumerate() {
        for (likely, prefix) in variants.into_iter().enumerate() {
            for same in 0..=1 {
                let word = (prefix << 16) | if same == 1 { 1 } else { 3 };
                for (i, sample) in samples.into_iter().chain([None]).enumerate() {
                    // ORI v0,ra,0 or ORI a0,zero,1.
                    for (kind, slot) in [0x37e2_0000, 0x3404_0001].into_iter().enumerate() {
                        rows.check(
                            "allegrex-path",
                            &[op as u32, likely as u32, same, i as u32, kind as u32],
                            observe(word, op < 6 && same == 0, sample, slot),
                        );
                    }
                }
            }
        }
    }
}
