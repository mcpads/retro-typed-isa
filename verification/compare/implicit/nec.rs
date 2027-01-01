use super::{Rows, project};
use typed_isa_core::StaticSemantics;
use v810::{ExceptionState, Location as L, PswField as P, SystemRegister as S, V810};

pub(super) fn compare(rows: &mut Rows) {
    for state in 0..5 {
        for word in [0x6000u32, 0x601f, 0x2460, 0x2c60, 0x1c00_f860, 0x6400] {
            let (i, mut f) = V810::decode_with_semantics(&word.to_le_bytes(), &0x8000).unwrap();
            if state < 4 {
                let psw = ExceptionState {
                    ep: state & 1 != 0,
                    np: state & 2 != 0,
                };
                f = V810::semantics_with_exception_state(i.instruction(), 0x8000, psw).unwrap();
            }
            rows.check(
                "nec-frame",
                &[state, word],
                project(&f.location_accesses, |l| {
                    Some(match l {
                        L::Psw(P::DuplexedExceptionPending) => 0,
                        L::Psw(P::ExceptionPending) => 1,
                        L::SystemRegister(S::Psw) => 2,
                        L::SystemRegister(S::Ecr) => 3,
                        L::Psw(P::InterruptDisable) => 4,
                        L::Psw(P::AddressTrapEnable) => 5,
                        L::SystemRegister(S::Eipc) => 6,
                        L::SystemRegister(S::Eipsw) => 7,
                        L::SystemRegister(S::Fepc) => 8,
                        L::SystemRegister(S::Fepsw) => 9,
                        _ => return None,
                    })
                }),
            );
        }
    }
    let (_, f) = V810::decode_with_semantics(&[0x83, 0xe8, 0, 0], &0x8000).unwrap();
    rows.check(
        "nec-caxi",
        &[0xe883],
        project(&f.location_accesses, |l| {
            Some(match l {
                L::Register(r) => match r.index() {
                    3 => 0,
                    4 => 1,
                    30 => 2,
                    _ => panic!("unexpected CAXI register"),
                },
                L::Memory(m) => {
                    assert_eq!(m.byte_len, 4);
                    3
                }
                _ => return None,
            })
        }),
    );
}
