//! PSX-SPX CPU Specifications, COP0 r6 (TAR) and CAUSE.BD/BT.
use psx_r3000a::{Assembler, Cop0Register, Instruction as I, Location, PsxR3000A};
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics};

#[test]
fn explicit_trap_can_save_a_taken_branch_target() {
    let pc = 0xbfc0_0000;
    let tar = Location::Cop0(Cop0Register::new(6).unwrap());
    assert_eq!(Cop0Register::TAR.index(), 6);
    for trap in [I::Syscall { code: 0 }, I::Break { code: 0 }] {
        let mut assembler = Assembler::new();
        assembler.emit(I::J { target: pc + 16 }).emit(trap);
        let program = assembler.assemble(pc).unwrap();
        let [jump, slot] = program.instructions() else {
            unreachable!()
        };
        let seq = PsxR3000A::analyze_sequence([(pc, jump), (pc + 4, slot)]).unwrap();
        assert!(seq.may_write::<PsxR3000A>(&tar), "{slot:?}");

        // The standalone point does not say whether the trap is in
        // a taken slot. The same instruction outside a slot leaves TAR alone.
        let facts = &seq.instructions()[1].semantics;
        assert!(facts.location_accesses.iter().any(|a| {
            a.location == tar
                && a.kind == AccessKind::Write
                && a.occurrence == AccessOccurrence::Conditional
        }));
    }
}

#[test]
fn tar_is_neither_an_ordinary_branch_output_nor_a_writable_transfer() {
    // J 0xbfc00010 / BEQ zero,zero,+3 / MTC0 zero,TAR / MFC0 t0,TAR
    let tar = Location::Cop0(Cop0Register::TAR);
    for word in [0x0bf0_0004u32, 0x1000_0003, 0x4080_3000, 0x4008_3000] {
        let (_, f) = PsxR3000A::decode_with_semantics(&word.to_le_bytes(), &0xbfc0_0000).unwrap();
        assert!(!f.may_write::<PsxR3000A>(&tar));
        assert_eq!(f.may_read::<PsxR3000A>(&tar), word == 0x4008_3000);
    }
}
