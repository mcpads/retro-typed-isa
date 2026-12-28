//! NEC U10082E §§2.2, 5.2 (LDSR, STSR) and Fig. 7-2. Check the
//! selected register, data direction and any command-specific storage.
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics,
    StorageRelation::{Disjoint, Overlapping, Same},
    TypedIsa,
};
use v810::{
    ExceptionState, Instruction as I, Location as L, PswField, Register, SystemRegister as S, V810,
};
const SYSTEM: [(u16, S); 10] = [
    (0, S::Eipc),
    (1, S::Eipsw),
    (2, S::Fepc),
    (3, S::Fepsw),
    (4, S::Ecr),
    (5, S::Psw),
    (6, S::Pir),
    (7, S::Tkcw),
    (24, S::Chcw),
    (25, S::Adtre),
];

#[test]
fn system_transfers_in_each_exception_state() {
    let mut counts = [0; 3];

    for (load, opcode) in [(true, 0x7000u16), (false, 0x7400)] {
        for n in 0..32 {
            let r = Register::new(n as u8).unwrap();
            for id in 0..32 {
                let wire = (opcode | n << 5 | id).to_le_bytes();
                let decoded = V810::decode_one(&wire, &0);
                let Some(&(_, sys)) = SYSTEM.iter().find(|(selector, _)| *selector == id) else {
                    counts[0] += 1;
                    assert!(decoded.is_err());
                    continue;
                };
                let ins = if load {
                    I::LoadSystemRegister {
                        source: r,
                        destination: sys,
                    }
                } else {
                    I::StoreSystemRegister {
                        source: sys,
                        destination: r,
                    }
                };
                let admitted = !load || !matches!(id, 4 | 6 | 7);
                assert_eq!(V810::form(&ins).is_ok(), admitted, "{ins:?}");
                let encoded = V810::encode_one(&ins, &0);
                let facts = V810::semantics(&ins, &0);
                if !admitted {
                    counts[1] += 1;
                    assert!(decoded.is_err() && encoded.is_err() && facts.is_err());
                    continue;
                }
                counts[2] += 1;
                assert_eq!(encoded.unwrap().as_slice(), wire);
                assert_eq!(decoded.unwrap().instruction(), &ins);
                let facts = facts.unwrap();
                assert!(facts.static_references.is_empty());
                for bits in 0..4 {
                    let state = ExceptionState {
                        ep: bits & 1 != 0,
                        np: bits & 2 != 0,
                    };
                    let f = V810::semantics_with_exception_state(&ins, 0, state).unwrap();
                    assert_eq!(f.location_accesses, facts.location_accesses);
                }
                let mut expected = vec![(L::SystemRegister(sys), if load { Write } else { Read })];
                if load || n != 0 {
                    expected.push((L::Register(r), if load { Read } else { Write }));
                }
                let ports = &facts.location_accesses;
                let unconditional = ports.iter().filter(|a| a.occurrence == Always);
                assert_eq!(unconditional.clone().count(), expected.len());
                for (loc, kind) in expected {
                    assert!(
                        unconditional
                            .clone()
                            .any(|a| a.kind == kind && a.location == loc),
                        "{ins:?}"
                    );
                }
                // Only a nonzero register number can supply ICR or ICD.
                // A dump reads the cache and writes the image. A restore reverses both.
                let transfers = load && id == 24 && n != 0;
                for kind in [Read, Write] {
                    let count = ports
                        .iter()
                        .filter(|a| a.occurrence == Conditional && a.kind == kind)
                        .count();
                    assert_eq!(count, 2 * usize::from(transfers), "{ins:?}");
                    if transfers {
                        for loc in [L::CacheImage(r), L::InstructionCache] {
                            assert!(ports.iter().any(|a| a.occurrence == Conditional
                                && a.kind == kind
                                && a.location == loc));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(counts, [1408, 96, 544]);
}

#[test]
fn whole_psw_and_the_architectural_fields() {
    use PswField::*;
    let mut locs = SYSTEM.map(|(_, s)| L::SystemRegister(s)).to_vec();
    locs.extend(
        [
            Zero,
            Sign,
            Overflow,
            Carry,
            FloatingPrecision,
            FloatingUnderflow,
            FloatingOverflow,
            FloatingDivideByZero,
            FloatingInvalidOperation,
            FloatingReservedOperand,
            InterruptDisable,
            AddressTrapEnable,
            ExceptionPending,
            DuplexedExceptionPending,
            InterruptLevel,
        ]
        .map(L::Psw),
    );
    for (i, a) in locs.iter().enumerate() {
        for (j, b) in locs.iter().enumerate() {
            let expected = if i == j {
                Same
            } else if (i == 5 && j >= 10) || (j == 5 && i >= 10) {
                Overlapping
            } else {
                Disjoint
            };
            assert_eq!(V810::storage_relation(a, b), expected, "{a:?} vs {b:?}");
        }
    }
}
