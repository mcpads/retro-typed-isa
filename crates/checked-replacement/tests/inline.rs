//! Behavioral tests at a declared Z80 patch site.

use checked_replacement::{CheckError, InlineReplacement, Inventory};
use typed_isa_core::{Destination, EdgeKind, StaticSemantics};
use z80::{
    AssembledProgram, Assembler, ByteOperand, ByteRegister, Instruction as I, Location,
    MemoryAddress, Reference, Z80,
};

const START: u16 = 0x4000;

fn program(code: impl IntoIterator<Item = I>) -> AssembledProgram {
    Assembler::new().emit_all(code).assemble(START).unwrap()
}

fn site<'a>(original: &'a [u8], candidate: &'a AssembledProgram) -> InlineReplacement<'a, 'a, Z80> {
    InlineReplacement {
        original,
        replacement: candidate.bytes(),
        spans: candidate.instruction_spans(),
        protected: &[],
        entries: &[],
        retained: &[],
    }
}

fn point(offset: usize) -> Option<u16> {
    START.checked_add(offset.try_into().ok()?)
}

fn memory(reference: &Reference) -> Option<Vec<u16>> {
    match *reference {
        Reference::Memory { address, byte_len } => Some(
            (0..byte_len)
                .map(|i| address.wrapping_add(u16::from(i)))
                .collect(),
        ),
        Reference::PortImmediateLow(_) => Some(vec![]),
    }
}

#[test]
fn new_instruction_boundaries_preserve_the_entry_and_resume_but_refuse_an_interior_entry() {
    let old = program([I::Nop, I::Nop]);
    let new = program([I::LdRImm(ByteOperand::A, 7)]);
    let caller = Z80::analyze_sequence([(0x2000, &I::Jp(START))]).unwrap();
    let mut request = site(old.bytes(), &new);
    request.entries = &[START];
    let retained = [&caller];
    request.retained = &retained;
    let checked = request.check(point, |pc| *pc, memory).unwrap();
    assert_eq!(checked.original_analysis().instructions().len(), 2);
    assert_eq!(checked.replacement_analysis().instructions().len(), 1);
    assert_eq!(checked.replacement(), new.bytes());

    let caller = Z80::analyze_sequence([(0x2000, &I::Jp(START + 1))]).unwrap();
    assert_eq!(caller.edges()[0].destination, Destination::External);
    let mut request = site(old.bytes(), &new);
    let retained = [&caller];
    request.retained = &retained;
    assert!(matches!(
        request.check(point, |pc| *pc, memory),
        Err(CheckError::Incoming { offset: 1, .. })
    ));

    let mut request = site(old.bytes(), &new);
    request.entries = &[START + 1];
    assert!(matches!(
        request.check(point, |pc| *pc, memory),
        Err(CheckError::Entry { offset: 1, .. })
    ));
}

#[test]
fn unresolved_destinations_and_return_sites_need_their_own_evidence() {
    let code = program([I::Nop, I::Nop]);
    let ret = Z80::analyze_sequence([(0x1234, &I::Ret)]).unwrap();
    // The fixture maps a second window onto this site. The CALL itself is
    // outside the site, but resumption via the mirror cannot use its context.
    let caller = Z80::analyze_sequence([(0xbffd, &I::Call(0x2000))]).unwrap();
    let ret_inventory = [&ret];
    let call_inventory = [&caller];
    let check = |retained| {
        InlineReplacement {
            retained,
            ..site(code.bytes(), &code)
        }
        .check(point, |pc| *pc & 0x7fff, memory)
        .map(|_| ())
    };
    assert!(matches!(
        check(&ret_inventory),
        Err(CheckError::UnresolvedControl { .. })
    ));
    assert!(matches!(
        check(&call_inventory),
        Err(CheckError::Incoming {
            kind: EdgeKind::ReturnSite,
            offset: 0,
            ..
        })
    ));
}

#[test]
fn reads_are_allowed_but_writes_include_unknown_aliases() {
    let read = program([I::LdRR(ByteOperand::A, ByteOperand::IndirectHl)]);
    let store = program([I::LdRR(ByteOperand::IndirectHl, ByteOperand::A)]);
    let protected = [Location::Memory {
        address: MemoryAddress::Absolute(0x7000),
        byte_len: 1,
    }];
    let request = |candidate| InlineReplacement {
        protected: &protected,
        ..site(read.bytes(), candidate)
    };
    request(&read).check(point, |pc| *pc, memory).unwrap();
    assert!(matches!(
        request(&store).check(point, |pc| *pc, memory),
        Err(CheckError::Clobber {
            instruction: 0,
            protected: 0
        })
    ));

    let load = program([I::LdRImm(ByteOperand::A, 1)]);
    let mut same_write = site(load.bytes(), &load);
    same_write.protected = &[Location::ByteRegister(ByteRegister::A)];
    assert!(matches!(
        same_write.check(point, |pc| *pc, memory),
        Err(CheckError::Clobber { .. })
    ));
}

#[test]
fn references_preserve_direction_and_must_be_resolved_across_their_full_extent() {
    let read = program([I::LdAAddr(0x9000)]);
    let write = program([I::LdAddrA(0x9000)]);
    assert!(matches!(
        site(read.bytes(), &write).check(point, |pc| *pc, memory),
        Err(CheckError::ChangedReferences)
    ));
    assert!(matches!(
        site(read.bytes(), &read).check(point, |pc| *pc, |_| None),
        Err(CheckError::UnmappedReference {
            inventory: Inventory::Replacement,
            ..
        })
    ));

    let overlapping = program([I::LdHLAddr(START - 1)]);
    assert!(matches!(
        site(overlapping.bytes(), &overlapping).check(point, |pc| *pc, memory),
        Err(CheckError::ReferenceOverlap {
            inventory: Inventory::Replacement,
            offset: 0,
            ..
        })
    ));

    let referring = Z80::analyze_sequence([(0x2000, &I::LdHLAddr(0xbfff))]).unwrap();
    let request = InlineReplacement {
        retained: &[&referring],
        ..site(read.bytes(), &read)
    };
    assert!(matches!(
        request.check(point, |pc| *pc & 0x7fff, memory),
        Err(CheckError::ReferenceOverlap {
            inventory: Inventory::Retained(0),
            offset: 0,
            ..
        })
    ));
}

#[test]
fn wrong_extents_bad_decode_and_unrelated_spans_never_reach_write_planning() {
    let nop = program([I::Nop]);
    let pair = program([I::Nop, I::Nop]);
    assert!(matches!(
        site(nop.bytes(), &pair).check(point, |pc| *pc, memory),
        Err(CheckError::Extent { .. })
    ));
    let partial = program([I::LdAAddr(0x9000)]);
    assert!(matches!(
        site(&partial.bytes()[..2], &pair).check(point, |pc| *pc, memory),
        Err(CheckError::Decode {
            inventory: Inventory::Original,
            offset: 0,
            ..
        })
    ));
    let foreign = Assembler::new().emit(I::Nop).assemble(START + 1).unwrap();
    assert!(matches!(
        site(nop.bytes(), &foreign).check(point, |pc| *pc, memory),
        Err(CheckError::Span { offset: 0 })
    ));
    let mut missing = site(pair.bytes(), &pair);
    missing.spans = nop.instruction_spans();
    assert!(matches!(
        missing.check(point, |pc| *pc, memory),
        Err(CheckError::Span { offset: 1 })
    ));
    assert!(matches!(
        site(pair.bytes(), &pair).check(point, |_| 0, memory),
        Err(CheckError::Placement { offset: 1 })
    ));
}

#[test]
fn control_changes_in_either_inventory_need_a_different_policy() {
    let jump = program([I::Jr(12)]);
    let nops = program([I::Nop, I::Nop]);
    for (source, candidate, expected) in [
        (&jump, &nops, Inventory::Original),
        (&nops, &jump, Inventory::Replacement),
    ] {
        assert!(
            matches!(site(source.bytes(), candidate).check(point, |pc| *pc, memory),
            Err(CheckError::Control { inventory, .. }) if inventory == expected)
        );
    }
}
