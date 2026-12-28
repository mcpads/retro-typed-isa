//! EE Core User's Manual v6.0 p. 25. The two standalone instructions
//! may both be legal, even when the particular pair is prohibited.
use r5900::{AnalysisPoint, Assembler, R5900, decode_word, encode_word};
use typed_isa_core::{FlowGraph, StaticSemantics};

const PC: u32 = 0x1000;

#[track_caller]
fn check(owner: u32, next: u32, in_assembly: bool, in_flow: bool) {
    let a = decode_word(owner, PC).unwrap();
    let b = decode_word(next, PC + 4).unwrap();
    assert_eq!(encode_word(&a, PC).unwrap(), owner);
    assert_eq!(encode_word(&b, PC + 4).unwrap(), next);
    let entry = AnalysisPoint::new(PC);
    R5900::semantics(&a, &entry).unwrap();
    R5900::semantics(&b, &AnalysisPoint::new(PC + 4)).unwrap();
    let assembled = Assembler::new()
        .emit(a.clone())
        .emit(b.clone())
        .assemble(PC);
    let code = [(PC + 4, b), (PC, a)];
    let graph = FlowGraph::<R5900>::propagate_with_slots(&code, entry, |_, _| true);
    assert_eq!(
        (assembled.is_ok(), graph.is_ok()),
        (in_assembly, in_flow),
        "{owner:08x} {next:08x}"
    );
}

#[test]
fn both_sync_families_cache_and_eret() {
    for slot in [0x0000_000f, 0x0000_040f, 0xbc0c_0000, 0x4200_0018] {
        for owner in [0x1022_0008, 0x5022_0008, 0x0800_0410, 0x0020_0008] {
            check(owner, slot, false, false);
        }
    }
}

#[test]
fn likely_only_restrictions() {
    for slot in [
        0x0020_0029,
        0x0438_000e,
        0x0439_0003,
        0x4200_0001,
        0x4200_0002,
        0x4200_0006,
    ] {
        check(0x1022_0008, slot, true, true);
        for owner in [0x5022_0008, 0x5000_0008, 0x4502_0008, 0x4903_0008] {
            check(owner, slot, false, false);
        }
        // BNEL r1,r1 never schedules a slot node. The emitter still
        // sees two adjacent words in a prohibited instruction sequence.
        check(0x5421_0008, slot, false, true);
    }
    check(0x5022_0008, 0x4200_0008, true, true); // TLBP
    check(0x1022_0008, 0x5421_0008, false, false); // BNEL r1,r1 in another slot
}
