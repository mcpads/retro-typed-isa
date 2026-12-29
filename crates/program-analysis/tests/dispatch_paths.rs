//! IDT R30xx Appendix A. Branches and JR take their operands before the
//! slot. These words and observed PCs are independent of the assembler.
use program_analysis::{
    ByteSpan, RegisterProfile,
    dispatch::{PsxPathContract as Contract, PsxPathError as Error, PsxPaths, PsxTable},
    memory::{ImageError, MappedError, Policy, Reason, StorageWindow},
};
use psx_r3000a::{Instruction as I, PsxR3000A as Cpu, Register as R, decode_word};
use typed_isa_core::FlowGraph;

const RET: u32 = 0x03e0_0008;
const STORE: u32 = 0xad0a_0200; // SW t2,512(t0)
const PREFIX: [u32; 8] = [
    0x2c88_0002,
    0x1100_001e,
    0, // SLTIU t0,a0,2 / BEQ t0,zero,128 / slot
    0x0004_4080,
    0x8d09_0100,
    0, // SLL t0,a0,2 / LW t1,256(t0) / NOP
    0x0120_0008,
    0, // JR t1 / slot
];

fn code(start: u32, words: &[u32]) -> Vec<(u32, I)> {
    words
        .iter()
        .enumerate()
        .map(|(i, &word)| {
            let pc = start + 4 * i as u32;
            (pc, decode_word(word, pc).unwrap())
        })
        .collect()
}

fn verify(
    prefix: [u32; 8],
    cases: [u32; 2],
    tail: &[u32],
    fallback: &[u32],
    contract: Contract<'_>,
) -> Result<PsxPaths, Error> {
    // Place the default first, out of address order.
    let mut tails = code(128, fallback);
    tails.extend(code(64, tail));
    PsxTable {
        code: &code(0, &prefix),
        base: 256,
        bytes: &cases.map(u32::to_le_bytes).concat(),
        expected: &cases,
        fallback: 128,
    }
    .verify_paths(&tails, &contract)
}

fn span(a: u32, n: u32) -> ByteSpan {
    ByteSpan::new(a, n).unwrap()
}

fn contract<'a>(readable: &'a [ByteSpan], writable: &'a [ByteSpan]) -> Contract<'a> {
    Contract {
        memory: Policy {
            readable,
            writable,
            protected: &[],
        },
        ..Contract::default()
    }
}

#[test]
fn shared_destinations_keep_their_own_memory_obligations() {
    let table = [span(256, 4), span(260, 4)];
    let both = [span(512, 8)];
    fn run(c: Contract<'_>) -> Result<PsxPaths, Error> {
        verify(PREFIX, [64; 2], &[STORE, RET, 0], &[RET, 0], c)
    }
    let p = run(contract(&table, &both)).unwrap();
    assert_eq!(p.dispatch().cases(), [64, 64]);
    assert_eq!(p.successors(8).unwrap(), [12, 128]);
    assert_eq!(p.successors(24).unwrap(), [28]);
    assert_eq!(p.successors(28).unwrap(), [64]);
    assert_eq!(p.successors(72).unwrap(), []);
    assert_eq!(p.successors(76), None);
    assert_eq!(
        p.live_in(R::T2, false),
        [0, 4, 8, 12, 16, 20, 24, 28, 64].into()
    );
    assert!(p.live_in(R::ZERO, true).is_empty());
    assert_eq!(p.live_in(R::T1, false), [24].into());
    assert_eq!(p.live_in(R::A0, false), [0, 4, 8, 12].into());
    assert!(run(contract(&table, &[span(512, 4)])).is_err());
    assert!(run(contract(&table, &[span(516, 4)])).is_err());
    assert!(matches!(
        run(contract(&[span(256, 7), span(263, 1)], &both)),
        Err(Error::Access {
            pc: 16,
            reason: Reason::Outside { .. }
        })
    ));
    let plain = FlowGraph::<Cpu>::propagate_with_slots(&code(0, &PREFIX), 0, Cpu::slot).unwrap();
    assert_eq!(plain.opaque_exits().collect::<Vec<_>>(), [7]);
    assert!(plain.successors(7).unwrap().is_empty());
}

#[test]
fn jump_uses_the_old_target_and_result_uses_both_slots() {
    let mut prefix = PREFIX;
    prefix[7] = 0x2529_01c0; // ADDIU t1,t1,448. Sample 64 then write 512.
    let table = [span(256, 8)];
    let grants = [span(512, 4)];
    let mut c = contract(&table, &grants);
    c.returns = &[(R::V0, 513)];
    // SW t2,0(t1) / JR ra / ADDIU v0,t1,1.
    let run = |default| {
        verify(
            prefix,
            [64; 2],
            &[0xad2a_0000, RET, 0x2522_0001],
            &[RET, default],
            c,
        )
    };
    let p = run(0x3402_0201).unwrap();
    assert_eq!(p.successors(28).unwrap(), [64]);
    assert_eq!(p.live_in(R::T1, false), [24, 28, 64, 68, 72].into());
    assert!(p.live_in(R::V0, true).is_empty());
    assert!(matches!(
        run(0),
        Err(Error::Result {
            pc: 132,
            register: R::V0,
            expected: 513
        })
    ));
    // The fallback cannot inherit a single in-range selector.
    c.returns = &[(R::A0, 0)];
    assert!(matches!(
        verify(PREFIX, [64; 2], &[RET, 0x3404_0000], &[RET, 0], c),
        Err(Error::Result { pc: 132, .. })
    ));
}

#[test]
fn guard_slot_store_needs_a_proved_address_and_cannot_alias_the_image() {
    let mut prefix = PREFIX;
    prefix[2] = 0xafb0_0004; // SW s0,4(sp)
    let run = |c| verify(prefix, [64; 2], &[RET, 0], &[RET, 0], c);
    let table = [span(256, 8)];
    let mut c = contract(&table, &[ByteSpan::ALL]);
    assert!(matches!(run(c), Err(Error::Access { pc: 8, .. })));
    c.entry = &[(R::SP, 509)];
    assert!(matches!(run(c), Err(Error::Access { pc: 8, .. })));
    c.entry = &[(R::SP, 60)];
    assert!(matches!(
        run(c),
        Err(Error::Mapped(MappedError::Image(ImageError::Write {
            input: 2,
            ..
        })))
    ));
    c.entry = &[(R::SP, 508)];
    assert_eq!(run(c).unwrap().live_in(R::S0, false), [0, 4, 8].into());
    let low = StorageWindow {
        logical: span(0, 515),
        space: 1,
        offset: 0,
    };
    let high = StorageWindow {
        logical: span(515, 1),
        space: 1,
        offset: 263,
    };
    let denied = [low, high];
    c.windows = Some(&denied);
    assert!(matches!(
        run(c),
        Err(Error::Mapped(MappedError::Alias {
            input: 2,
            address: 515,
            alias: 263,
            ..
        }))
    ));
    let clear = [low, StorageWindow { space: 2, ..high }];
    c.windows = Some(&clear);
    run(c).unwrap();
    c.windows = Some(&clear[..1]);
    assert!(matches!(
        run(c),
        Err(Error::Mapped(MappedError::Unmapped { address: 515, .. }))
    ));
}

#[test]
fn every_entry_and_exit_uses_the_same_preservation_contract() {
    let reads = [span(256, 8)];
    let mut c = contract(&reads, &[]);
    let run = |prefix, c| verify(prefix, [64; 2], &[RET, 0], &[RET, 0], c);
    for entry in [
        &[(R::ZERO, 0)][..],
        &[(R::A0, 0)],
        &[(R::T2, 1), (R::T2, 1)],
    ] {
        c.entry = entry;
        assert!(matches!(run(PREFIX, c), Err(Error::Input(_))));
    }
    c.entry = &[(R::S0, 7)];
    c.returns = c.entry;
    c.preserves = &[R::S0];
    run(PREFIX, c).unwrap();
    c.preserves = &[R::T1];
    assert!(matches!(
        run(PREFIX, c),
        Err(Error::Clobber {
            pc: 16,
            register: R::T1
        })
    ));
    c.preserves = &[];
    let mut prefix = PREFIX;
    prefix[7] = 0x341f_0000;
    assert!(matches!(
        run(prefix, c),
        Err(Error::Clobber {
            pc: 28,
            register: R::RA
        })
    ));
    assert!(matches!(
        verify(PREFIX, [64; 2], &[RET, 0], &[RET, 0x341d_0200], c),
        Err(Error::Clobber {
            pc: 132,
            register: R::SP
        })
    ));
}

#[test]
fn reject_independent_entry_into_slots_open_edges_and_detached_code() {
    let reads = [span(256, 8)];
    let c = contract(&reads, &[]);
    let run = |words: &[u32]| verify(PREFIX, [64; 2], words, &[RET, 0], c);
    // A separate graph could reach 72 as an ordinary instruction.
    assert!(matches!(
        verify(PREFIX, [64, 72], &[0, RET, 0, RET, 0], &[RET, 0], c),
        Err(Error::Slot(72))
    ));
    assert!(matches!(run(&[0x0800_0000, 0]), Err(Error::Reentry(0))));
    assert!(matches!(run(&[0x0800_0048, 0]), Err(Error::Exit(68))));
    assert!(matches!(run(&[0x0160_0008, 0]), Err(Error::Exit(68))));
    assert!(matches!(run(&[RET, 0, 0]), Err(Error::Detached(72))));
    assert!(matches!(
        run(&[0x8c0b_0100, 0x0160_5021, RET, 0]),
        Err(Error::Pending(68))
    ));
    assert!(matches!(run(&[RET, 0x8c0b_0100]), Err(Error::Pending(68))));
    assert!(run(&[0x0c00_0020, 0]).is_err()); // JAL
    assert!(run(&[0x0000_000c]).is_err()); // SYSCALL
    assert!(run(&[RET]).is_err());
    assert!(run(&[]).is_err());
}

#[test]
fn backward_demand_closes_cycles_but_each_node_needs_a_path_to_return() {
    let reads = [span(256, 8)];
    let run = |words: &[u32]| verify(PREFIX, [64; 2], words, &[RET, 0], contract(&reads, &[]));
    // BNE a1,zero,64 / NOP / JR ra / ADDU v0,t2,zero
    let p = run(&[0x14a0_ffff, 0, RET, 0x0140_1021]).unwrap();
    assert_eq!(p.successors(68).unwrap(), [64, 72]);
    assert_eq!(
        p.live_in(R::T2, false),
        [0, 4, 8, 12, 16, 20, 24, 28, 64, 68, 72, 76].into()
    );
    assert!(matches!(run(&[0x0800_0010, 0]), Err(Error::NoReturn(64))));
    // One successful branch cannot excuse the other branch's closed cycle.
    assert!(matches!(
        run(&[0x14a0_0003, 0, RET, 0, 0x0800_0014, 0]),
        Err(Error::NoReturn(80))
    ));
}

#[test]
fn load_delays_keep_visible_and_scheduled_values_distinct_at_a_join() {
    let reads = [span(256, 8)];
    let c = contract(&reads, &[]);
    // LW t2,256(zero) / JR ra / ADDU v0,t2,zero. JR's slot reads
    // the new value. With all arrivals from LW the old value is dead.
    let tail = [0x8c0a_0100, RET, 0x0140_1021];
    let p = verify(PREFIX, [64; 2], &tail, &[RET, 0], c).unwrap();
    assert_eq!(p.live_in(R::T2, false), [72].into());
    // The second selector reaches JR directly, with no pending load.
    let other = verify(PREFIX, [64, 68], &tail, &[RET, 0], c).unwrap();
    assert_eq!(
        other.live_in(R::T2, false),
        [0, 4, 8, 12, 16, 20, 24, 28, 68, 72].into()
    );
    // An opposite unaligned merge consumes a bypassed input. The first
    // partial load still reads the incoming value.
    let merged = [0x880a_0104, 0x980a_0101, RET, 0x0140_1021];
    let p = verify(PREFIX, [64; 2], &merged, &[RET, 0], c).unwrap();
    let live = p.live_in(R::T2, false);
    assert!(live.contains(&64));
    assert!(!live.contains(&68));
    assert!(!live.contains(&72));
    assert!(live.contains(&76));
}

#[test]
fn both_arms_see_the_guard_slot_and_the_comparison_precedes_it() {
    // Copy the unsigned comparison result into v0 in the BEQ slot.
    // Only in-range rows see 1, so only they subtract 1 before returning.
    let mut prefix = PREFIX;
    prefix[2] = 0x0100_1021; // ADDU v0,t0,zero
    let reads = [span(256, 8)];
    let mut c = contract(&reads, &[]);
    c.entry = &[(R::T0, 17), (R::V0, 99)];
    c.returns = &[(R::V0, 0)];
    let common = [RET, 0x2442_ffff];
    let p = verify(prefix, [64; 2], &common, &[RET, 0], c).unwrap();
    assert!(!p.live_in(R::V0, true).contains(&8));
    assert_eq!(p.live_in(R::T0, false), [4, 8, 16].into());
    assert!(matches!(
        verify(prefix, [64; 2], &common, &common, c),
        Err(Error::Result {
            pc: 132,
            register: R::V0,
            expected: 0
        })
    ));
    assert!(matches!(
        verify(prefix, [64; 2], &[RET, 0], &[RET, 0], c),
        Err(Error::Result {
            pc: 68,
            register: R::V0,
            expected: 0
        })
    ));
}
