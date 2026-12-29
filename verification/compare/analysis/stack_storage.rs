//! Compare byte reservations from actual certified routines with the
//! independently numbered stack cycles in AnalysisInputs.StackStorage.
use super::Rows;
use program_analysis::{
    ByteSpan,
    frames::{Call, Contract, StackBounds, StackError, StackReservation, verify_calls},
    memory::StorageWindow,
};

fn root() -> StackBounds {
    use program_analysis::frames::z80::certify;
    use z80::{
        Instruction as I,
        StackRegister::{Bc, De},
    };
    let spec = Contract {
        alignment: 1,
        returns: (),
        calls: &[],
        preserves: &[],
    };
    let leaf = certify(
        &[
            (0x2000, I::Push(De)),
            (0x2001, I::Pop(De)),
            (0x2002, I::Ret),
        ],
        0x2000,
        &spec,
    )
    .unwrap();
    let root = certify(
        &[
            (0x1000, I::Push(Bc)),
            (0x1001, I::Call(0x2000)),
            (0x1004, I::Pop(Bc)),
            (0x1005, I::Ret),
        ],
        0x1000,
        &Contract {
            calls: &[Call {
                input: 1,
                target: 0x2000,
                preserves: &[],
                returns: (),
            }],
            ..spec
        },
    )
    .unwrap();
    verify_calls(&[root, leaf]).unwrap()
}

fn results(bounds: &StackBounds, sp: u32) -> Vec<u32> {
    let map = [StorageWindow {
        logical: ByteSpan::ALL,
        space: 0,
        offset: 0,
    }];
    match bounds.verify_storage(0, sp, ByteSpan::ALL, &[], &map) {
        Ok(StackReservation {
            private: Some(p),
            incoming: Some(r),
            returned_sp,
        }) => vec![1, p.first(), p.last(), r.first(), r.last(), returned_sp],
        Err(StackError::Range) => vec![0],
        other => panic!("unexpected stack outcome {other:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    use program_analysis::frames::w65c816::certify;
    use w65c816::{AnalysisPoint, CodeLocation, CpuMode, ReturnAddressRule::*, decode_bytes};
    let z = root();
    for sp in [5, 6, 7, 0xfffd, 0xfffe, 0xffff] {
        rows.check("stackZ80", &[sp], results(&z, sp));
    }
    for (n, ret, returns) in [(2, 0x60, Subroutine), (3, 0x6b, LongSubroutine)] {
        let mode = CpuMode::Emulation;
        let code = [0x48, 0x68, ret]
            .into_iter()
            .enumerate()
            .map(|(i, op)| {
                (
                    CodeLocation::new(0x80, i as u16),
                    decode_bytes(&[op], mode.widths()).unwrap().instruction,
                )
            })
            .collect::<Vec<_>>();
        let r = certify(
            &code,
            AnalysisPoint::new(code[0].0, mode),
            &Contract {
                alignment: 1,
                preserves: &[],
                calls: &[],
                returns,
            },
        )
        .unwrap();
        let b = verify_calls(&[r]).unwrap();
        for sp in [0xff, 0x100, 0x101, 0x1fc, 0x1fd, 0x1fe, 0x1ff] {
            rows.check("stackWdc", &[n, sp], results(&b, sp));
        }
    }
    let span = |start, n| ByteSpan::new(start, n).unwrap();
    let win = |start, n, space, offset| StorageWindow {
        logical: span(start, n),
        space,
        offset,
    };
    for space in [1, 2, 3] {
        for off in [0, 4, 5, 6, 7, 8, 9] {
            let map = [
                win(0x1000, 6, 3, 0),
                win(0x2000, 3, 4, 0),
                win(0x8ffa, 6, 1, 0),
                win(0x9000, 2, space, off),
                win(0xb000, 1, 2, 8),
            ];
            let ok = match z.verify_storage(0, 0x9000, span(0x8ffa, 8), &[span(0xb000, 1)], &map) {
                Ok(_) => 1,
                Err(StackError::Alias { .. }) => 0,
                Err(e) => panic!("unexpected alias error {e:?}"),
            };
            rows.check("stackAlias", &[space, off], [ok]);
        }
    }
}
