//! Proposals have no permission, code inventory or storage identities.
//! Reusing a valid table after changing those inputs must recheck them.
#![cfg(feature = "z80-core")]
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        AllowedExit::External, CertificateBatchError as Batch, CertificateError as Bad,
        CompletionError, EntryErrors, ExitSite, Image, ImageContract, ImageEntry, ImageError,
        MappedError, Policy, StorageWindow,
    },
};
use z80::{
    ByteRegister::*,
    Instruction as I,
    Location::{self, ByteRegister as R},
    Z80,
};

fn span(start: u32, count: u32) -> ByteSpan {
    ByteSpan::new(start, count).unwrap()
}
fn site(entry: usize, input: usize) -> ExitSite {
    ExitSite {
        entry,
        input,
        slot_owner: None,
    }
}
fn map(at: u32, n: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(at, n),
        space: 7,
        offset,
    }
}

const REGS: [Location; 6] = [R(B), R(C), R(D), R(E), R(H), R(L)];
fn values(n: u32) -> [(Location, u32); 6] {
    [
        (R(B), 0),
        (R(C), n),
        (R(D), 0xc0),
        (R(E), 0),
        (R(H), 0x80),
        (R(L), 0),
    ]
}

#[test]
fn repetitions_at_the_same_pc_need_independent_coverage_and_exact_exits() {
    let code = [(0, I::Ldir), (2, I::LdDEA)];
    let image = Image::<Z80>::new(&code).prepare().unwrap();
    let inputs = [values(1), values(2)];
    let entries = inputs.each_ref().map(|x| ImageEntry {
        point: 0,
        locations: &REGS,
        inputs: x,
    });
    let policy = Policy {
        readable: &[span(0x8000, 2)],
        writable: &[span(0xc000, 3)],
        protected: &[],
    };
    let rules = [(site(0, 1), External(3)), (site(1, 1), External(3))];
    let contract = ImageContract {
        exits: &rules,
        old_reads: &[],
    };
    let certs = entries.each_ref().map(|e| {
        RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, e.locations, e.inputs)
            .unwrap()
            .with_repeats()
            .unwrap()
            .certificate()
    });
    let report = image
        .check_certified_complete(&entries, &certs, &policy, &contract)
        .unwrap();
    assert_eq!(report.analyses().len(), 2);
    assert!(matches!(
        image.check_certified_complete(&entries, &certs[..1], &policy, &contract),
        Err(Batch::Count {
            entries: 2,
            certificates: 1
        })
    ));
    assert!(matches!(
        image.check_certified_complete(&entries[..1], &certs, &policy, &contract),
        Err(Batch::Count {
            entries: 1,
            certificates: 2
        })
    ));
    assert!(matches!(
        image.check_certified_complete(&[], &certs[..0], &policy, &contract),
        Err(Batch::Complete(CompletionError::Entries(
            EntryErrors::Empty
        )))
    ));
    let mut swapped = certs.clone();
    swapped.reverse();
    let result = image.check_certified_complete(&entries, &swapped, &policy, &contract);
    assert!(
        matches!(result,Err(Batch::Complete(CompletionError::Entries(EntryErrors::Failed(v)))) if matches!(v.as_slice(),[(0,Bad::MissingEntry),(1,Bad::MissingEntry)]))
    );
    assert!(
        matches!(image.check_certified_complete(&entries,&certs,&policy,&ImageContract{exits:&rules[..1],old_reads:&[]}),
        Err(Batch::Complete(CompletionError::MissingExit(s))) if s==site(1,1))
    );

    // A mirror intersects the final DE write for the second case only.
    for (offset, end) in [(99, 3), (0, 3), (99, 1)] {
        let mapped = image
            .map_storage(
                &[
                    map(0, 3, 0),
                    map(3, 1, end),
                    map(0xc000, 2, 10),
                    map(0xc002, 1, offset),
                ],
                &policy,
            )
            .unwrap();
        let checked = mapped.check_certified_complete(&entries, &certs, &contract);
        if offset == 0 {
            assert!(
                matches!(checked,Err(Batch::Complete(CompletionError::Entries(EntryErrors::Failed(v)))) if matches!(v.as_slice(),[(1,Bad::Obligation(MappedError::Alias{input:1,address:0xc002,..}))]))
            );
        } else if end == 1 {
            assert!(
                matches!(checked,Err(Batch::Complete(CompletionError::Target(s))) if s==site(0,1))
            );
        } else {
            checked.unwrap();
        }
    }
}

#[test]
fn a_certificate_cannot_grant_a_write_over_detached_code() {
    let code = [(0, I::LdDEA), (0x8020, I::Nop)];
    let inputs = [(R(D), 0x80), (R(E), 0x20)];
    let regs = [R(D), R(E)];
    let entry = ImageEntry {
        point: 0,
        locations: &regs,
        inputs: &inputs,
    };
    let base = RegisterAnalysis::<Z80>::analyze_with_inputs(&code, 0, &regs, &inputs).unwrap();
    let cert = base.guarded().certificate();
    let p = Policy {
        writable: &[span(0x8020, 1)],
        ..Policy::default()
    };
    cert.check(&base, &p).unwrap();
    let image = Image::<Z80>::new(&code).prepare().unwrap();
    assert!(matches!(
        image.check_certificate(&entry, &cert, &p),
        Err(Bad::Obligation(ImageError::Write {
            input: 0,
            address: 0x8020,
            ..
        }))
    ));
}

#[test]
fn a_guarded_mapping_rechecks_permissions_aliases_and_targets() {
    let code = [
        (0, I::AluImm(z80::AluOperation::Cp, 0)),
        (2, I::JpCond(z80::Condition::Z, 10)),
        (5, I::LdDEA),
    ];
    let image = Image::<Z80>::new(&code).prepare().unwrap();
    let p = Policy {
        writable: &[span(0x8020, 1)],
        ..Policy::default()
    };
    let regs = [R(A), R(D), R(E)];
    let rules = [(site(0, 1), External(10)), (site(0, 2), External(6))];
    let contract = ImageContract {
        exits: &rules,
        old_reads: &[],
    };
    for a in [0, 1] {
        let inputs = [(R(A), a), (R(D), 128), (R(E), 32)];
        let entries = [ImageEntry {
            point: 0,
            locations: &regs,
            inputs: &inputs,
        }];
        let certs = [image
            .verify_guarded(0, &regs, &inputs, &p)
            .unwrap()
            .guarded()
            .certificate()];
        image
            .check_certified_complete(&entries, &certs, &p, &contract)
            .unwrap();
        assert_eq!(
            image
                .check_certificate(&entries[0], &certs[0], &Policy::default())
                .is_ok(),
            a == 0
        );
        for (offset, target) in [(1, 10), (80, 10), (80, 0)] {
            let mapped = image
                .map_storage(
                    &[map(0, 7, 0), map(10, 1, target), map(0x8020, 1, offset)],
                    &p,
                )
                .unwrap();
            let write_ok = a == 0 || offset == 80;
            assert_eq!(
                mapped.check_certificate(&entries[0], &certs[0]).is_ok(),
                write_ok
            );
            assert_eq!(
                mapped
                    .check_certified_complete(&entries, &certs, &contract)
                    .is_ok(),
                write_ok && target == 10
            );
        }
    }
}
