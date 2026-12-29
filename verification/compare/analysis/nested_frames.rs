//! Materialize PUSH BC / CALL / POP BC sequences from separate source
//! listings. The Lean side enumerates active chains directly.
use super::Rows;
use program_analysis::frames::{
    Call, Contract, verify_calls,
    z80::{Routine, certify},
};
use z80::{Instruction as I, StackRegister::Bc};

fn body(at: u16, pairs: u16, sites: &[(u16, u16)]) -> Routine {
    let mut ops = Vec::new();
    let mut calls = Vec::new();
    let mut pc = at;
    for (saved, target) in
        std::iter::once((pairs, None)).chain(sites.iter().map(|&(n, t)| (n, Some(t))))
    {
        for _ in 0..saved {
            ops.push((pc, I::Push(Bc)));
            pc += 1;
        }
        if let Some(target) = target {
            calls.push(Call {
                input: ops.len(),
                target,
                preserves: &[],
                returns: (),
            });
            ops.push((pc, I::Call(target)));
            pc += 3;
        }
        for _ in 0..saved {
            ops.push((pc, I::Pop(Bc)));
            pc += 1;
        }
    }
    ops.push((pc, I::Ret));
    calls.reverse();
    certify(
        &ops,
        at,
        &Contract {
            alignment: 1,
            calls: &calls,
            returns: (),
            preserves: &[],
        },
    )
    .unwrap()
}

pub(super) fn compare(rows: &mut Rows) {
    for mask in 0..8 {
        for ab in [0u16, 2, 5] {
            for ac in [0u16, 1, 4] {
                for bc in [0u16, 3] {
                    let mut a = Vec::new();
                    let mut b = Vec::new();
                    if mask & 1 != 0 {
                        a.push((ab, 0x2000));
                    }
                    if mask & 2 != 0 {
                        a.push((ac, 0x3000));
                    }
                    if mask & 4 != 0 {
                        b.push((bc, 0x3000));
                    }
                    let routines = [
                        body(0x1000, 4, &a),
                        body(0x2000, 1, &b),
                        body(0x3000, 3, &[]),
                    ];
                    let result = verify_calls(&routines).unwrap();
                    let peaks = [0, 1, 2].map(|i| {
                        let mut total = 0;
                        let mut owner = i;
                        for site in result.chain(i).unwrap() {
                            assert_eq!(site.caller, owner);
                            assert_eq!(site.record, 2);
                            owner = site.callee;
                            total += site.depth + 2;
                        }
                        total += routines[owner].local().peak;
                        assert_eq!(result.peak(i), Some(total));
                        total
                    });
                    rows.check(
                        "nestedFrames",
                        &[mask, ab.into(), ac.into(), bc.into()],
                        peaks,
                    );
                }
            }
        }
    }
}
