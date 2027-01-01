//! SH-2 manual, JSR, BSR, RTS and MOV.L. The owner samples the target.
//! The slot supplies inputs. The return slot is part of the promise.
use program_analysis::{
    ReadyError,
    RegisterValue::Constant,
    calls::{
        Contract, Error, Function, InstalledRegionError, Origin,
        RegionExit::{Call, Fallthrough},
        VerifiedCallees, Violation,
    },
};
use sh2::{
    Instruction as I,
    Location::{self as L, Register as G},
    Register as R, Sh2,
};
use typed_isa_core::PathError;

fn code(at: u32, words: &[u16]) -> Vec<(u32, I)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &w)| (at + 2 * i as u32, sh2::decode_word(w).unwrap()))
        .collect()
}
fn body(ops: &[(u32, I)]) -> Function<'_, I, L> {
    Function::new(ops[0].0, ops, Contract::default())
}

#[test]
fn only_bits_shared_by_every_saved_word_survive_a_private_reload() {
    use program_analysis::KnownBits;
    let first = code(32, &[0x000b, 0x0009]);
    let last = code(64, &[0x000b, 0x0009]);
    let sink = Function::new(
        64,
        &last,
        Contract {
            stack_arguments: 4,
            ..Default::default()
        },
    );
    // The arms store different values to the same word *before* the
    // join. Neither the original register nor a single origin survives.
    for (lent, scratch) in [(0, 0), (4, 0), (0, 4)] {
        let middle = Function::new(
            32,
            &first,
            Contract {
                stack_arguments: lent,
                ..Default::default()
            },
        );
        let verified =
            VerifiedCallees::<Sh2>::verify(&[middle, sink.clone()], 4, &[], |_| false).unwrap();
        let caller = code(
            0,
            &[
                0xe930, 0x2f96, // MOV #48,R9 ; push R9
                0x8901, // BT 10
                0xe931, 0x2f92, // MOV #49,R9 ; MOV.L R9,@R15
                0xb009, 0x0009, // BSR 32, NOP
                0x64f2, // MOV.L @R15,R4
                0xb016, 0x0009, // BSR 64, NOP
            ],
        );
        let proof = verified
            .verify_region(
                body(&caller).with_scratch(scratch),
                Call {
                    site: 16,
                    resume: 20,
                },
                &[],
                |_| false,
            )
            .unwrap();
        let input = proof.inputs(16).unwrap();
        let bits = input.registers().known_bits(&G(R::R4));
        let word = input.stack_word(0).unwrap();
        assert_eq!(word.bits, bits);
        assert_eq!(word.origin, None);
        assert_eq!(word.value.constant(), None);
        if lent == 0 && scratch == 0 {
            assert_eq!(bits.masked(0x30), Some(0x30));
            assert_eq!(bits.masked(0x31), None);
        } else {
            assert_eq!(bits, KnownBits::UNKNOWN);
        }
    }
}

#[test]
fn a_parallel_return_copies_bits_from_the_input_even_when_its_source_changes() {
    use program_analysis::RegisterValue::EntryOffset;
    let source = G(R::R9);
    let result = G(R::R4);
    let callee = code(32, &[0x6493, 0x000b, 0xe900]); // R4 = R9, RTS, R9 = 0
    let sink = code(64, &[0x000b, 0x0009]);
    let returns = [
        (source, Constant(0)),
        (
            result,
            EntryOffset {
                base: source,
                offset: 0,
            },
        ),
    ];
    let contract = Contract {
        returns: &returns,
        ..Default::default()
    };
    let set = VerifiedCallees::<Sh2>::verify(
        &[body(&sink), Function::new(32, &callee, contract)],
        4,
        &[],
        |_| false,
    )
    .unwrap();
    let caller = code(
        0,
        &[
            0xe930, 0x8900, 0xe931, // R9 = 48 or 49
            0xb00b, 0x0009, // BSR 32, NOP
            0xb019, 0x0009, // BSR 64, NOP
        ],
    );
    let proof = set
        .verify_region(
            body(&caller),
            Call {
                site: 10,
                resume: 14,
            },
            &[],
            |_| false,
        )
        .unwrap();
    let regs = proof.inputs(10).unwrap().registers();
    assert_eq!(regs.known_bits(&source).masked(u32::MAX), Some(0));
    assert_eq!(regs.known_bits(&result).masked(0x30), Some(0x30));
    assert_eq!(regs.known_bits(&result).masked(1), None);
}

#[test]
fn every_arrival_and_every_overwrite_must_be_accounted_for() {
    use program_analysis::KnownBits;
    let target = code(64, &[0x000b, 0x0009]);
    let callees = VerifiedCallees::<Sh2>::verify(&[body(&target)], 4, &[], |_| false).unwrap();
    let check = |other: u16, slot: u16| {
        let caller = code(
            0,
            &[
                0xe930,
                0x8900,
                0xe900 | other, // R9 is 48 or other
                0xb01b,
                slot,
            ],
        );
        let proof = callees
            .verify_region(
                body(&caller),
                Call {
                    site: 6,
                    resume: 10,
                },
                &[],
                |_| false,
            )
            .unwrap();
        proof.inputs(6).unwrap().registers().known_bits(&G(R::R9))
    };
    assert_eq!(check(49, 0x0009).masked(0x30), Some(0x30));
    assert_eq!(check(32, 0x0009).masked(0x30), None);
    assert_eq!(check(49, 0xe911), KnownBits::constant(17));
    assert_eq!(check(49, 0x6923), KnownBits::UNKNOWN); // MOV R2,R9
    assert_eq!(check(49, 0x6922), KnownBits::UNKNOWN); // MOV.L @R2,R9
}

#[test]
fn reusing_a_closed_graph_keeps_nested_calls_stack_costs_and_exact_installed_bytes() {
    // Two independent callers load the target from different literal pools.
    // The middle function saves PR, calls a leaf and restores PR before RTS.
    let middle = [0x4f22u16, 0xb00d, 0x0009, 0x4f26, 0x000b, 0x0009];
    let leaf = [0x2f96, 0x000b, 0x69f6]; // push R9, RTS, pop R9
    let m = code(64, &middle);
    let l = code(96, &leaf);
    let keep = [G(R::R9)];
    let saved = Contract {
        preserves: &keep,
        ..Default::default()
    };
    let prior = VerifiedCallees::<Sh2>::verify(
        &[Function::new(96, &l, saved), Function::new(64, &m, saved)],
        4,
        &[(120, [1, 2, 3, 4])],
        |_| false,
    )
    .unwrap();
    assert_eq!(prior.graph().stack(64).unwrap().bound(), Some(8));
    for (entry, value) in [(0, 23u16), (32, 79)] {
        // MOV.L @(12,PC),R2 ; JSR @R2 ; MOV #value,R9 ; MOV R9,R0
        let root = [0xd203, 0x420b, 0xe900 | value, 0x6093];
        let ops = code(entry, &root);
        let mut image = [0; 128];
        for (pc, words) in [(entry, root.as_slice()), (64, &middle), (96, &leaf)] {
            for (i, w) in words.iter().enumerate() {
                let at = pc as usize + i * 2;
                image[at..at + 2].copy_from_slice(&w.to_be_bytes());
            }
        }
        image[120..124].copy_from_slice(&[1, 2, 3, 4]);
        image[entry as usize + 19] = 64;
        let sites = [(entry + 2, 64)];
        let check = |image: &[u8]| {
            prior.verify_installed_region(
                body(&ops).with_indirect_calls(&sites),
                Fallthrough(entry + 8),
                &[(entry + 16, 64u32.to_be_bytes())],
                |_| false,
                image,
                |p| Some(p as usize),
            )
        };
        let proof = check(&image).unwrap();
        assert_eq!(
            proof.graph.reachable(entry).unwrap().collect::<Vec<_>>(),
            [entry, 64, 96]
        );
        assert_eq!(proof.graph.stack(entry).unwrap().bound(), Some(8));
        assert_eq!(
            proof.operands(entry + 6).unwrap().get(&keep[0]),
            Constant(value.into())
        );
        assert_eq!(
            proof.inputs(entry + 2).unwrap().origin(&keep[0]),
            Some(Origin::Constant(value.into()))
        );
        assert!(proof.inputs(66).is_none() && proof.operands(96).is_none());
        for pc in [entry, entry + 5, entry + 19, 66, 101, 121] {
            image[pc as usize] ^= 1;
            assert!(
                matches!(check(&image), Err(InstalledRegionError::Output(_))),
                "{pc}"
            );
            image[pc as usize] ^= 1;
        }
        assert!(prior.graph().stack(entry).is_none());
    }
}

#[test]
fn require_actual_code_and_a_closed_graph_even_for_unused_definitions() {
    let leaf = code(32, &[0x000b, 0x0009]);
    let checked = |fs: &[Function<'_, I, L>]| {
        VerifiedCallees::<Sh2>::verify(fs, 4, &[], |_| false).map(|_| ())
    };
    assert!(matches!(
        checked(&[body(&leaf), Function::external(64, Contract::default())]),
        Err(Error::Contract(64))
    ));
    assert!(matches!(
        checked(&[body(&leaf).with_exit_jumps(&[(32, 40)])]),
        Err(Error::Contract(32))
    ));
    let recursive = code(32, &[0x4f22, 0xbffd, 0x0009, 0x4f26, 0x000b, 0x0009]);
    // Calling a point inside the same inventory can fail at path
    // closure already. Two distinct bodies below isolate cycle detection.
    assert!(checked(&[body(&recursive)]).is_err());
    let a = code(32, &[0x4f22, 0xb00d, 0x0009, 0x4f26, 0x000b, 0x0009]);
    let b = code(64, &[0x4f22, 0xbfed, 0x0009, 0x4f26, 0x000b, 0x0009]);
    assert!(matches!(
        checked(&[body(&a), body(&b)]),
        Err(Error::Recursion)
    ));
    let bad = code(32, &[0x000b, 0xe907]);
    assert!(matches!(
        checked(&[Function::new(
            32,
            &bad,
            Contract {
                preserves: &[G(R::R9)],
                ..Default::default()
            }
        )]),
        Err(Error::Path {
            entry: 32,
            source: PathError::Rejected(1, ReadyError::Policy(Violation::Preservation(_)))
        })
    ));
}

#[test]
fn ending_at_a_call_checks_slot_link_depth_inputs_and_no_caller_return_claims() {
    let leaf = code(32, &[0x000b, 0x0009]);
    let req = [(G(R::R9), 48..=48)];
    let function = Function::new(
        32,
        &leaf,
        Contract {
            requires: &req,
            stack_arguments: 8,
            ..Default::default()
        },
    );
    let prior = VerifiedCallees::<Sh2>::verify(&[function], 8, &[(40, [0; 4])], |_| false).unwrap();
    let end = Call { site: 4, resume: 8 };
    let check = |words: &[u16], contract, end| {
        prior.verify_region(
            Function::new(0, &code(0, words), contract),
            end,
            &[],
            |_| false,
        )
    };
    let good = [0x7ff8, 0x0009, 0xb00c, 0xe930];
    let proof = check(&good, Contract::default(), end).unwrap();
    assert_eq!(
        proof.inputs(4).unwrap().registers().get(&G(R::R9)),
        Constant(48)
    );
    assert_eq!(proof.graph.stack(0).unwrap().bound(), Some(8));
    assert!(matches!(
        check(
            &good,
            Contract {
                preserves: &[G(R::R8)],
                ..Default::default()
            },
            end
        ),
        Err(Error::Contract(0))
    ));
    for (op, index) in [(0x7ffc, 0), (0x7ff4, 0), (0xe931, 3), (0x412a, 3)] {
        let mut invalid = good;
        invalid[index] = op;
        assert!(
            matches!(
                check(&invalid, Contract::default(), end),
                Err(Error::Path {
                    source: PathError::Rejected(3, _),
                    ..
                })
            ),
            "{op:x}"
        );
    }
    assert!(check(&good, Contract::default(), Fallthrough(8)).is_err());
    assert!(
        check(
            &[0x7ff8, 0x0009, 0xb00c, 0xe930, 0x0009],
            Contract::default(),
            Fallthrough(10)
        )
        .is_err()
    );
    assert!(matches!(
        prior.verify_region(body(&leaf), end, &[], |_| false),
        Err(Error::Inventory(32))
    ));
    assert!(matches!(
        prior.verify_region(body(&code(0, &good)), end, &[(40, [1; 4])], |_| false),
        Err(Error::Inventory(40))
    ));
    assert!(matches!(
        prior.verify_region(
            body(&code(36, &[0xbffc, 0xe930])),
            Call {
                site: 36,
                resume: 40
            },
            &[],
            |_| false
        ),
        Err(Error::Inventory(40))
    ));
}
