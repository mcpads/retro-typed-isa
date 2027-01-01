//! Compare logical, mapped and fixed-table obligations on the same entries.
//! Counters, addresses and exit PCs follow the instruction bytes directly.
#![cfg(any(feature = "z80-core", feature = "w65c816"))]
use program_analysis::{
    ByteSpan,
    memory::{
        AllowedExit::External, CertificateBatchError, CertificateError, CompletionError,
        EntryErrors, ExitSite, Image, ImageContract, ImageEntry, MappedError, Policy,
        StorageWindow,
    },
};

fn span(at: u32, bytes: u32) -> ByteSpan {
    ByteSpan::new(at, bytes).unwrap()
}

fn window(at: u32, bytes: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(at, bytes),
        space: 0,
        offset,
    }
}

fn exit(entry: usize, input: usize) -> ExitSite {
    ExitSite {
        entry,
        input,
        slot_owner: None,
    }
}

#[cfg(feature = "z80-core")]
#[test]
fn copy_and_final_store_are_conditional_but_exit_approvals_are_structural() {
    use z80::{
        AluOperation, ByteRegister::*, Condition, Instruction as I, Location::ByteRegister as R,
        Z80,
    };
    // CP 0 / JP NZ,20h / LDIR / LD (DE),A. The third destination
    // byte belongs to the ordinary store after two copied bytes.
    let code = [
        (7, I::LdDEA),
        (5, I::Ldir),
        (2, I::JpCond(Condition::Nz, 0x20)),
        (0, I::AluImm(AluOperation::Cp, 0)),
    ];
    let image = Image::<Z80>::new(&code).prepare().unwrap();
    let regs = [A, B, C, D, E, H, L].map(R);
    let seed = |a| {
        regs.into_iter()
            .zip([a, 0, 2, 0xc0, 0, 0x80, 0])
            .collect::<Vec<_>>()
    };
    let inputs = [seed(1), seed(0)];
    let entries = inputs.each_ref().map(|values| ImageEntry {
        point: 0,
        locations: &regs,
        inputs: values,
    });
    let rules = [0, 1]
        .map(|e| [(exit(e, 2), External(0x20)), (exit(e, 0), External(8))])
        .concat();
    let contract = ImageContract {
        exits: &rules,
        old_reads: &[],
    };
    let policy = Policy {
        readable: &[span(0x8000, 2)],
        writable: &[span(0xc000, 3)],
        protected: &[],
    };
    let checked = image
        .verify_guarded_repeat_complete(&entries, &policy, &contract)
        .unwrap();
    let analyses = checked.analyses();
    assert_eq!(analyses[0].branch_taken(1), Some(true));
    assert!(!analyses[0].reachable(2));
    assert!(analyses[0].blocks(2).unwrap().is_empty());
    assert_eq!(analyses[1].branch_taken(1), Some(false));
    assert_eq!(analyses[1].blocks(2).unwrap()[0].lengths(), 2..=2);
    assert_eq!(analyses[1].values_before(3, &R(E)), Some(vec![2]));
    let certs = analyses.iter().map(|a| a.certificate()).collect::<Vec<_>>();
    // The structural exit after the skipped copy is still required.
    let missing = ImageContract {
        exits: &rules[..1],
        old_reads: &[],
    };
    assert!(matches!(
        image.verify_guarded_repeat_complete(&entries[..1], &Policy::default(), &missing),
        Err(CompletionError::MissingExit(s)) if s == exit(0, 0)
    ));
    assert!(matches!(
        image.check_certified_complete(&entries[..1], &certs[..1], &Policy::default(), &missing),
        Err(CertificateBatchError::Complete(CompletionError::MissingExit(s))) if s == exit(0, 0)
    ));
    for offset in [1, 2, 3] {
        let end = 0xc000 + offset;
        let windows = [
            window(0, 9, 0),
            window(0x20, 1, 0x20),
            window(0xc000, offset, 0x100),
            window(end, 4 - offset, 6),
        ];
        let mapped = image.map_storage(&windows, &policy).unwrap();
        let direct = mapped.verify_guarded_repeat_complete(&entries, &contract);
        let rechecked = mapped.check_certified_complete(&entries, &certs, &contract);
        if offset == 3 {
            direct.unwrap();
            rechecked.unwrap();
            continue;
        }
        let input = usize::from(offset == 1);
        assert!(matches!(
            direct, Err(CompletionError::Entries(EntryErrors::Failed(v)))
                if matches!(v.as_slice(), [(1, MappedError::Alias {input: i, address, alias: 6, ..})] if *i == input && *address == end)
        ));
        assert!(matches!(
            rechecked, Err(CertificateBatchError::Complete(CompletionError::Entries(EntryErrors::Failed(v))))
                if matches!(v.as_slice(), [(1, CertificateError::Obligation(MappedError::Alias {input: i, address, alias: 6, ..}))] if *i == input && *address == end)
        ));
    }
}

#[cfg(feature = "w65c816")]
#[test]
fn m8_preserves_the_high_counter_and_x8_wraps_only_the_index() {
    use w65c816::{
        AccumulatorView::Full, AnalysisPoint, CodeLocation, CpuMode, Location::Register,
        RegisterLocation::*, W65C816M8X8, Width::Eight, decode_bytes,
    };
    let mode = CpuMode::NATIVE_M8_X8;
    let pc = |offset| CodeLocation::new(0x80, offset);
    let point = |offset| AnalysisPoint::new(pc(offset), mode);
    let regs = [Accumulator(Full), X(Eight), Y(Eight)].map(Register);
    for (op, first, last) in [(0x54, 255, 254), (0x44, 0, 1)] {
        // MVN/MVP with C=0100 perform 257 writes, including one full
        // index wrap. The mirror at offset 256 of the transfer is benign
        // only if its first visit is benign too.
        let code = [(
            pc(0),
            decode_bytes(&[op, 0x34, 0x12], mode.widths())
                .unwrap()
                .instruction,
        )];
        let image = Image::<W65C816M8X8>::new(&code).prepare().unwrap();
        let inputs = [
            (regs[0].clone(), 256),
            (regs[1].clone(), first),
            (regs[2].clone(), first),
        ];
        let entries = [ImageEntry {
            point: point(0),
            locations: &regs,
            inputs: &inputs,
        }];
        let policy = Policy {
            readable: &[span(0x120000, 256)],
            writable: &[span(0x340000, 256)],
            protected: &[],
        };
        let contract = ImageContract {
            exits: &[(exit(0, 0), External(point(3)))],
            old_reads: &[],
        };
        let analysis = image
            .verify_guarded_repeats(point(0), &regs, &inputs, &policy)
            .unwrap();
        assert_eq!(analysis.blocks(0).unwrap()[0].lengths(), 257..=257);
        assert_eq!(analysis.values_after(0, &regs[0]), Some(vec![65535]));
        assert_eq!(analysis.values_after(0, &regs[2]), Some(vec![255 - first]));
        let certs = [analysis.certificate()];
        for target in [0, 300] {
            let mapped = image
                .map_storage(
                    &[
                        window(0x800000, 4, 0),
                        window(0x340000, last, 10),
                        window(0x340000 + last, 1, target),
                        window(0x340001 + last, 255 - last, 310),
                    ],
                    &policy,
                )
                .unwrap();
            let result = mapped.verify_guarded_repeat_complete(&entries, &contract);
            let checked = mapped.check_certified_complete(&entries, &certs, &contract);
            if target == 0 {
                assert!(
                    matches!(result, Err(CompletionError::Entries(EntryErrors::Failed(v))) if
                    matches!(v.as_slice(),[(0,MappedError::Alias {address, ..})] if *address==0x340000+last))
                );
                assert!(
                    matches!(checked,Err(CertificateBatchError::Complete(CompletionError::Entries(EntryErrors::Failed(v)))) if
                    matches!(v.as_slice(),[(0,CertificateError::Obligation(MappedError::Alias {address, ..}))] if *address==0x340000+last))
                );
            } else {
                result.unwrap();
                checked.unwrap();
            }
        }
    }
}
