//! Contract examples with precomputed totals in bytes. IDT R30xx Software
//! Reference Manual, p. 22 and Appendix A, JAL and JALR. Each call suspends
//! the frame after its slot. The original Proof still distinguishes checked
//! code from assumed external implementations.
#![cfg(feature = "psx-r3000a-core")]
use program_analysis::calls::{
    Callback, Contract, Function, Permit, Proof,
    limits::{
        Boundary::{self, External},
        LimitCertificate,
        LimitError::*,
        Step,
        Target::*,
    },
    verify_psx, verify_psx_with_words,
};
use psx_r3000a::{Instruction, decode_word};

fn code<const N: usize>(pc: u32, words: [u32; N]) -> [(u32, Instruction); N] {
    std::array::from_fn(|i| {
        let at = pc + i as u32 * 4;
        (at, decode_word(words[i], at).unwrap())
    })
}

// IDT R30xx JAL and JR. Caller 100h calls 200h at depths 8 and 16.
// The second slot changes SP. Body 200h reserves at most 24 bytes and
// calls 400h at depth 8. An independent root at 300h calls 500h.
fn graph() -> Proof {
    let root = code(
        0x100,
        [
            0x27bd_fff8,
            0xafbf_0004, // ADDIU sp,-8 / SW ra,4(sp)
            0x0c00_0080,
            0, // JAL 200h / NOP
            0x0c00_0080,
            0x27bd_fff8, // JAL 200h / ADDIU sp,-8
            0x27bd_0008,
            0x8fbf_0004, // ADDIU sp,8 / LW ra,4(sp)
            0x27bd_0008,
            0x03e0_0008,
            0, // ADDIU sp,8 / JR ra / NOP
        ],
    );
    let child = code(
        0x200,
        [
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0100,
            0, // JAL 400h / NOP
            0x27bd_fff0,
            0x27bd_0010, // reserve and release 16 more
            0x8fbf_0004,
            0x27bd_0008,
            0x03e0_0008,
            0,
        ],
    );
    let other = code(
        0x300,
        [
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0140,
            0, // JAL 500h
            0x8fbf_0004,
            0x27bd_0008,
            0x03e0_0008,
            0,
        ],
    );
    verify_psx(
        &[
            Function::new(0x200, &child, Contract::default()),
            Function::external(0x500, Contract::default()),
            Function::new(0x300, &other, Contract::default()),
            Function::new(0x100, &root, Contract::default()),
            Function::external(0x400, Contract::default()),
        ],
        8,
        |_| false,
    )
    .unwrap()
}

#[test]
fn each_call_contributes_its_own_live_depth() {
    let p = graph();
    let budgets = [(External(0x400), 20)];
    let report = p.verify_stack_limit(0x100, 44, &budgets).unwrap();
    assert_eq!(report.root(), 0x100);
    assert_eq!(report.peak(), 44); // max(16,8+28,16+28)
    assert_eq!(report.assumptions(), budgets);
    assert_eq!(report.terminal_peak(), 20);
    assert_eq!(
        report.chain(),
        [
            Step {
                caller: 0x100,
                site: 0x110,
                depth: 16,
                target: Definition(0x200)
            },
            Step {
                caller: 0x200,
                site: 0x208,
                depth: 8,
                target: Assumed(External(0x400))
            },
        ]
    );
    let cert = LimitCertificate {
        peaks: [(0x100, 44), (0x200, 28)].into(),
    };
    assert_eq!(cert, report.certificate());
    assert_eq!(cert.check(&p, 0x100, 44, &budgets).unwrap(), report);
    assert_eq!(
        cert.check(&p, 0x100, 43, &budgets),
        Err(Exceeded {
            peak: 44,
            limit: 43
        })
    );
    assert_eq!(
        p.verify_stack_limit(0x100, 43, &budgets),
        Err(Exceeded {
            peak: 44,
            limit: 43
        })
    );
    assert_eq!(p.stack(0x100).unwrap().bound(), None);
    assert_eq!(p.stack(0x100).unwrap().checked(), 40);
    let less = [(External(0x400), 16)];
    let tied = p.verify_stack_limit(0x100, 40, &less).unwrap();
    assert_eq!(tied.chain(), &report.chain()[..1]);
    assert_eq!(tied.terminal_peak(), 24);
    assert_eq!(tied.assumptions(), less);
    assert_eq!(p.verify_stack_limit(0x200, 24, &less).unwrap().chain(), []);
    assert_eq!(
        p.verify_stack_limit(0x300, 17, &[(External(0x500), 9)])
            .unwrap()
            .peak(),
        17
    );
}

#[test]
fn exact_scope_includes_small_calls_and_excludes_unrelated_assumptions() {
    let p = graph();
    let cert = LimitCertificate {
        peaks: [(0x100, 40), (0x200, 24)].into(),
    };
    let x = External(0x400);
    let y = External(0x500);
    for (at, budgets, error) in [
        (0x100, vec![], Missing(x)),
        (0x100, vec![(x, 0), (x, 0)], Duplicate(x)),
        (0x100, vec![(x, u32::MAX), (x, 0)], Duplicate(x)),
        (0x100, vec![(x, u32::MAX), (y, 8)], Unexpected(y)),
        (0x100, vec![(y, 8)], Unexpected(y)),
        (
            0x100,
            vec![(x, 0), (External(0x200), 0)],
            Unexpected(External(0x200)),
        ),
        (0x400, vec![], UnknownRoot(0x400)),
        (0x600, vec![], UnknownRoot(0x600)),
    ] {
        assert_eq!(p.verify_stack_limit(at, 0, &budgets), Err(error));
        assert_eq!(cert.check(&p, at, 0, &budgets), Err(error));
    }
    let zero = [(x, 0)];
    let checked = cert.check(&p, 0x100, 40, &zero).unwrap();
    assert_eq!(checked.assumptions(), zero);
    assert_eq!(checked, p.verify_stack_limit(0x100, 40, &zero).unwrap());
}

#[test]
fn both_overstatements_and_understatements_fail_on_every_definition() {
    let p = graph();
    let budgets = [(External(0x400), 20)];
    let rejected = |rows: &[(u32, u32)]| {
        LimitCertificate {
            peaks: rows.iter().copied().collect(),
        }
        .check(&p, 0x100, u32::MAX, &budgets)
        .unwrap_err()
    };
    assert_eq!(rejected(&[(0x100, 44)]), MissingPeak(0x200));
    assert_eq!(rejected(&[(0x200, 28)]), MissingPeak(0x100));
    for entry in [0x300, 0x400, 0x500, 0x600] {
        assert_eq!(
            rejected(&[(0x100, 44), (0x200, 28), (entry, 0)]),
            UnexpectedPeak(entry)
        );
    }
    for claimed in [27, 29] {
        // Every edge out of the root still fits the modified child.
        assert_eq!(
            rejected(&[(0x100, 16 + claimed), (0x200, claimed)]),
            WrongPeak {
                entry: 0x200,
                claimed,
                required: 28
            }
        );
    }
    for claimed in [43, 45] {
        assert_eq!(
            rejected(&[(0x100, claimed), (0x200, 28)]),
            WrongPeak {
                entry: 0x100,
                claimed,
                required: 44
            }
        );
    }
}

#[test]
fn the_largest_depth_can_fit_exactly_or_overflow_by_one() {
    let p = graph();
    let budget = |n| [(External(0x400), n)];
    let exact = budget(u32::MAX - 24);
    let report = p.verify_stack_limit(0x100, u32::MAX, &exact).unwrap();
    assert_eq!(report.peak(), u32::MAX);
    assert_eq!(
        report
            .certificate()
            .check(&p, 0x100, u32::MAX, &exact)
            .unwrap(),
        report
    );
    let overflow = Overflow {
        caller: 0x100,
        site: 0x110,
    };
    let too_large = budget(u32::MAX - 23);
    assert_eq!(p.verify_stack_limit(0x100, 0, &too_large), Err(overflow));
    let false_claim = LimitCertificate {
        peaks: [(0x100, 0), (0x200, u32::MAX - 15)].into(),
    };
    assert_eq!(false_claim.check(&p, 0x100, 0, &too_large), Err(overflow));
    assert_eq!(
        p.verify_stack_limit(0x100, u32::MAX, &budget(u32::MAX)),
        Err(Overflow {
            caller: 0x200,
            site: 0x208
        })
    );
}

#[test]
fn distinct_guarded_sites_never_share_their_budget_by_word() {
    let code = code(
        0,
        [
            0x27bd_fff8,
            0xafbf_0004,
            0x8c08_0700,
            0, // LW t0,700h(zero) / NOP
            0x1100_0003,
            0,
            0x0100_f809,
            0, // BEQ t0,zero,20h / NOP / JALR ra,t0 / NOP
            0x8c08_0700,
            0, // reload the same word
            0x1100_0003,
            0,
            0x0100_f809,
            0, // BEQ t0,zero,38h / NOP / JALR ra,t0 / NOP
            0x8fbf_0004,
            0x27bd_0008,
            0x03e0_0008,
            0,
        ],
    );
    let callbacks = [0x18, 0x30].map(|site| Callback {
        site,
        word: 0x700,
        contract: Contract::default(),
        preserves: &[0x700],
    });
    let p = verify_psx_with_words(
        &[Function::new(0, &code, Contract::default()).with_callbacks(&callbacks)],
        8,
        &[],
        &[0x700],
        |_| Permit::Reject,
    )
    .unwrap()
    .graph;
    let key = |caller, site, word| Boundary::Callback { caller, site, word };
    let left = key(0, 0x18, 0x700);
    let right = key(0, 0x30, 0x700);
    let budgets = [(right, 16), (left, 12)];
    let report = p.verify_stack_limit(0, 24, &budgets).unwrap();
    assert_eq!(report.peak(), 24);
    assert_eq!(report.assumptions(), [(left, 12), (right, 16)]);
    assert_eq!(
        report.chain(),
        [Step {
            caller: 0,
            site: 0x30,
            depth: 8,
            target: Assumed(right)
        }]
    );
    let cert = LimitCertificate {
        peaks: [(0, 24)].into(),
    };
    assert_eq!(cert.check(&p, 0, 24, &budgets).unwrap(), report);
    assert_eq!(
        p.verify_stack_limit(0, 24, &budgets[..1]),
        Err(Missing(left))
    );
    assert_eq!(cert.check(&p, 0, 24, &budgets[..1]), Err(Missing(left)));
    for wrong in [
        External(0x700),
        key(8, 0x18, 0x700),
        key(0, 0x1c, 0x700),
        key(0, 0x18, 0x704),
    ] {
        let invalid = [(wrong, 12), (right, 16)];
        assert_eq!(
            p.verify_stack_limit(0, 24, &invalid),
            Err(Unexpected(wrong))
        );
        assert_eq!(cert.check(&p, 0, 24, &invalid), Err(Unexpected(wrong)));
    }
    let tied = [(right, 16), (left, 16)];
    assert_eq!(
        p.verify_stack_limit(0, 24, &tied).unwrap().chain()[0].site,
        0x18
    );
    assert_eq!(cert.check(&p, 0, 24, &tied).unwrap().chain()[0].site, 0x18);
    assert_eq!(p.stack(0).unwrap().bound(), None);
}

#[test]
fn a_closed_leaf_can_require_zero_bytes() {
    let code = code(0, [0x03e0_0008, 0]);
    let p = verify_psx(&[Function::new(0, &code, Contract::default())], 4, |_| {
        false
    })
    .unwrap();
    let report = p.verify_stack_limit(0, 0, &[]).unwrap();
    assert_eq!(report.peak(), 0);
    assert!(report.chain().is_empty());
    assert!(report.assumptions().is_empty());
    assert_eq!(report.certificate().check(&p, 0, 0, &[]).unwrap(), report);
}

#[test]
fn a_smaller_sibling_still_needs_its_shared_descendant() {
    // A diamond. 300h reserves 8 bytes, then calls 100h and 400h.
    // Their frames are 16 and 8 bytes. Each calls 200h, costing 8.
    // The local peak at 400h does not attain the root's maximum.
    let root = code(
        0x300,
        [
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0040,
            0,
            0x0c00_0100,
            0,
            0x8fbf_0004,
            0x27bd_0008,
            0x03e0_0008,
            0,
        ],
    );
    let large = code(
        0x100,
        [
            0x27bd_fff0,
            0xafbf_0004,
            0x0c00_0080,
            0,
            0x8fbf_0004,
            0x27bd_0010,
            0x03e0_0008,
            0,
        ],
    );
    let small = code(
        0x400,
        [
            0x27bd_fff8,
            0xafbf_0004,
            0x0c00_0080,
            0,
            0x8fbf_0004,
            0x27bd_0008,
            0x03e0_0008,
            0,
        ],
    );
    let leaf = code(0x200, [0x27bd_fff8, 0x03e0_0008, 0x27bd_0008]);
    let p = verify_psx(
        &[
            Function::new(0x400, &small, Contract::default()),
            Function::new(0x300, &root, Contract::default()),
            Function::new(0x200, &leaf, Contract::default()),
            Function::new(0x100, &large, Contract::default()),
        ],
        8,
        |_| false,
    )
    .unwrap();
    let report = p.verify_stack_limit(0x300, 32, &[]).unwrap();
    assert!(report.assumptions().is_empty());
    assert_eq!(report.peak(), 32);
    assert_eq!(report.terminal_peak(), 8);
    assert_eq!(
        report.chain().iter().map(|s| s.site).collect::<Vec<_>>(),
        [0x308, 0x108]
    );
    let mut cert = LimitCertificate {
        peaks: [(0x100, 24), (0x200, 8), (0x300, 32), (0x400, 16)].into(),
    };
    assert_eq!(cert.check(&p, 0x300, 32, &[]).unwrap(), report);
    for claimed in [8, 17] {
        cert.peaks.insert(0x400, claimed);
        assert_eq!(
            cert.check(&p, 0x300, 32, &[]),
            Err(WrongPeak {
                entry: 0x400,
                claimed,
                required: 16
            })
        );
    }
}
