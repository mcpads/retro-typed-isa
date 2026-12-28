//! Toshiba CPU900H-46, -129, -148 and TMP95C061B §3.3.1,
//! pp. 14–16. SWI skips the controller and priority-mask steps.
//! A saved frame includes SR and the four-byte next PC.
use tlcs900h::{
    AnalysisPoint, Boundary, CurrentBank, EffectiveAddress, ImplicitState, IndirectTarget,
    Instruction as I, Location as L, MainInstruction as M, MemoryLocation, Tlcs900H,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    ControlAction as A, ControlBoundary, ControlTarget, StaticSemantics, TypedIsa,
};

#[test]
fn all_eight_vectors_and_reti_preserve_the_frame_contract() {
    let mut failures = [0; 5];
    let xsp = L::Implicit(ImplicitState::StackPointer);
    let nest = L::ControlRegisterWord(0x3c);
    for bank in [
        CurrentBank::Unknown,
        CurrentBank::Known(0),
        CurrentBank::Known(1),
        CurrentBank::Known(2),
        CurrentBank::Known(3),
    ] {
        for (location, resume_pc) in [(0x234567, 0x234568), (0xffffff, 0)] {
            let at = AnalysisPoint {
                location,
                current_bank: bank,
            };
            for vector in 0..=8 {
                let entry = vector < 8;
                let stack = L::Memory(MemoryLocation {
                    address: if entry {
                        EffectiveAddress::StackPush
                    } else {
                        EffectiveAddress::Stack
                    },
                    byte_len: 6,
                });
                let (code, instruction, action) = if entry {
                    (
                        0xf8 + vector,
                        M::SoftwareInterrupt(vector),
                        A::Boundary(ControlBoundary::Trap {
                            kind: Boundary::SoftwareInterrupt(vector),
                            target: Some(ControlTarget::Indirect(
                                IndirectTarget::SoftwareInterruptVector(vector),
                            )),
                            resume: Some(AnalysisPoint {
                                location: resume_pc,
                                ..at
                            }),
                        }),
                    )
                } else {
                    (
                        7,
                        M::ReturnFromInterrupt,
                        A::ExceptionReturn {
                            target: IndirectTarget::InterruptFrame,
                        },
                    )
                };
                let i = I::Main(instruction);
                assert_eq!(
                    Tlcs900H::encode_one(&i, &location).unwrap().as_slice(),
                    [code]
                );
                let (d, facts) = Tlcs900H::decode_with_semantics(&[code], &at).unwrap();
                assert_eq!(d.instruction(), &i);
                assert_eq!(facts.control_flow.action, action);
                assert_eq!(facts.control_flow.fallthrough, None);
                assert!(facts.static_references.is_empty());
                let a = &facts.location_accesses;
                assert!(a.iter().all(|a| a.occurrence == Always));
                let has = |l, k| a.iter().any(|a| a.location == l && a.kind == k);
                assert!(has(xsp, Read) && has(xsp, Write));
                assert_eq!(has(stack, Write), entry);
                assert_eq!(has(stack, Read), !entry);
                failures[0] +=
                    usize::from(has(L::Status, Read) != entry || has(L::Status, Write) == entry);
                failures[1] += usize::from(!has(nest, Read));
                failures[2] += usize::from(!has(nest, Write));
                let slots: Vec<_> = a
                    .iter()
                    .filter(|a| a.location != stack && matches!(a.location, L::Memory(_)))
                    .collect();
                failures[3] += usize::from(if entry {
                    !matches!(slots.as_slice(),[s] if s.kind==Read && matches!(s.location,L::Memory(MemoryLocation{byte_len:4,..})))
                } else {
                    !slots.is_empty()
                });
                failures[4] += usize::from(a.len() != 6 + usize::from(entry));
            }
        }
    }
    assert_eq!(
        failures, [0; 5],
        "SR, INTNEST read and write, vector read, total"
    );
}

#[test]
fn vector_slots_are_distinct_but_their_base_is_product_specific() {
    use typed_isa_core::StorageRelation::{Disjoint, Same, Unknown};
    let slot = |n| {
        L::Memory(MemoryLocation {
            address: EffectiveAddress::SoftwareInterruptVector(n),
            byte_len: 4,
        })
    };
    for n in 0..8 {
        let (_, facts) =
            Tlcs900H::decode_with_semantics(&[0xf8 + n], &AnalysisPoint::new(0)).unwrap();
        let v = slot(n);
        assert!(
            facts
                .location_accesses
                .iter()
                .any(|a| a.location == v && a.kind == Read)
        );
        for m in 0..8 {
            assert_eq!(
                Tlcs900H::storage_relation(&v, &slot(m)),
                if n == m { Same } else { Disjoint }
            );
        }
        let concrete = L::Memory(MemoryLocation {
            address: EffectiveAddress::Operand(tlcs900h::MemoryAddress::Direct24(
                0xffff00 + 4 * u32::from(n),
            )),
            byte_len: 4,
        });
        assert_eq!(Tlcs900H::storage_relation(&v, &concrete), Unknown);
    }
}
