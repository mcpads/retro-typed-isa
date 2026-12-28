//! Original MC68000. Programmer's Reference Manual §§2.2 and 4,
//! User's Manual §§2 and 6.3.7. Source evaluation precedes destination.
use m68000::{
    AddressRegister::*,
    AddressRegisterLocation as B, AnalysisPoint, Boundary, CodeLocation, Location as L, Mc68000,
    MemoryAddress as M,
    PrivilegeMode::{self, *},
    SemanticError,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    ControlAction::Boundary as Exit,
    ControlBoundary::{Trap, Wait},
    StaticSemantics, StorageRelation as Relation,
};

const MODES: [PrivilegeMode; 3] = [User, Supervisor, Unknown];
fn at(mode: PrivilegeMode) -> AnalysisPoint {
    AnalysisPoint::new(CodeLocation::new(0x2000), mode)
}
fn bank(i: u16, mode: PrivilegeMode) -> B {
    if i < 7 {
        return B::Register([A0, A1, A2, A3, A4, A5, A6][i as usize]);
    }
    match mode {
        User => B::UserStackPointer,
        Supervisor => B::SupervisorStackPointer,
        Unknown => B::ActiveStackPointerUnknown,
    }
}

#[test]
fn status_operand_selects_the_successor_bank() {
    // ORI, ANDI, EORI, MOVE immediate, STOP.
    for op in [0x007cu16, 0x027c, 0x0a7c, 0x46fc, 0x4e72] {
        for word in 0u16..=65535 {
            let raw = [op.to_be_bytes(), word.to_be_bytes()].concat();
            for mode in MODES {
                let value = Mc68000::decode_with_semantics(&raw, &at(mode));
                if mode == Unknown {
                    assert!(matches!(
                        value,
                        Err(typed_isa_core::SourceSemanticsError::Semantics(
                            SemanticError::UnknownPrivilege
                        ))
                    ));
                    continue;
                }
                let flow = value.unwrap().1.control_flow;
                if mode == User {
                    assert!(
                        matches!(flow.action, Exit(Trap{kind:Boundary::PrivilegeViolation,resume:Some(point),..}) if point==at(User))
                    );
                    continue;
                }
                let set = word & 0x2000 != 0;
                let supervisor = match op {
                    0x007c => true,
                    0x0a7c => !set,
                    _ => set,
                };
                let next = if op == 0x4e72 {
                    let Exit(Wait {
                        kind: Boundary::Stop,
                        resume,
                    }) = flow.action
                    else {
                        panic!("missing wait")
                    };
                    resume
                } else {
                    flow.fallthrough.unwrap()
                };
                assert_eq!(next.privilege, if supervisor { Supervisor } else { User });
                assert_eq!(next.location, CodeLocation::new(0x2004));
            }
        }
    }
}

#[test]
fn two_memory_operands_with_the_same_register_stay_distinct() {
    let mut totals = [0usize; 2];
    let mut wrong = [0usize; 2];
    for (code, sizes) in [
        (0xb108u16, 3),
        (0x9108, 3),
        (0xd108, 3),
        (0x8108, 1),
        (0xc108, 1),
    ] {
        for sz in 0..sizes {
            for src in 0..8 {
                for dst in 0..8 {
                    let op = code | src | (dst << 9) | (sz << 6);
                    for mode in MODES {
                        let f = Mc68000::decode_with_semantics(&op.to_be_bytes(), &at(mode))
                            .unwrap()
                            .1;
                        let mut memory = Vec::new();
                        for a in f.location_accesses {
                            if let L::Memory(m) = a.location {
                                assert_eq!(m.element_byte_len, 1 << sz);
                                assert_eq!(m.element_count, 1);
                                memory.push((a.kind, a.location));
                            }
                        }
                        let cmp = code == 0xb108;
                        let which = usize::from(src == dst);
                        totals[which] += 1;
                        let first = if cmp {
                            M::Postincrement(bank(src, mode))
                        } else {
                            M::Predecrement(bank(src, mode))
                        };
                        assert!(matches!(memory[0],(Read,L::Memory(m)) if m.address==first));
                        let good = memory.len() == if cmp { 2 } else { 3 }
                            && memory[1].0 == Read
                            && (cmp || memory[2] == (Write, memory[1].1))
                            && Mc68000::storage_relation(&memory[0].1, &memory[1].1)
                                == if src == dst {
                                    Relation::Disjoint
                                } else {
                                    Relation::Unknown
                                };
                        wrong[which] += usize::from(!good);
                    }
                }
            }
        }
    }
    assert_eq!(totals, [11 * 56 * 3, 11 * 8 * 3]);
    assert_eq!(wrong, [0; 2]);
}

#[test]
fn unlink_reads_the_frame_register_before_replacing_sp() {
    let mut wrong = 0;
    for mode in MODES {
        for r in 0..8 {
            let op = 0x4e58u16 | r;
            let f = Mc68000::decode_with_semantics(&op.to_be_bytes(), &at(mode))
                .unwrap()
                .1;
            let reads = f
                .location_accesses
                .iter()
                .filter(|a| a.kind == Read)
                .collect::<Vec<_>>();
            let sp = bank(7, mode);
            let frame = bank(r, mode);
            let ptr = reads.iter().any(|a| a.location == L::AddressRegister(sp));
            let source = reads.iter().any(|a| {
                matches!(a.location,L::Memory(m)
              if m.address==M::AddressRegister(frame)&&m.element_byte_len==4)
            });
            wrong += usize::from(!source || ptr != (r == 7));
        }
    }
    assert_eq!(wrong, 0);
}
