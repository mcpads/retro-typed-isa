//! Both cases begin at the same PC. Report all failed entry numbers
//! before considering the independently listed exits.
use super::Rows;
use program_analysis::{
    ByteSpan,
    memory::{
        AllowedExit::External, CompletionError, EntryErrors, ExitSite, Image, ImageContract,
        ImageEntry, Policy,
    },
};
use z80::{
    ByteRegister::*,
    Instruction as I,
    Location::{self, ByteRegister as R},
    Z80,
};
fn site(entry: usize, input: usize) -> ExitSite {
    ExitSite {
        entry,
        input,
        slot_owner: None,
    }
}
fn verdict<T, E: std::error::Error + 'static>(
    res: Result<T, CompletionError<E, Location>>,
) -> Vec<u32> {
    use CompletionError::*;
    match res {
        Ok(_) => vec![0],
        Err(Entries(EntryErrors::Failed(bad))) => std::iter::once(1)
            .chain(bad.into_iter().map(|(i, _)| i as u32))
            .collect(),
        Err(MissingExit(_) | UnusedExit(_)) => vec![2],
        Err(e) => panic!("unexpected rejection {e:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    let copy = [(0, I::Ldir), (2, I::LdDEA)];
    let image = Image::<Z80>::new(&copy).prepare().unwrap();
    let regs = [R(B), R(C), R(D), R(E), R(H), R(L)];
    let first = (site(0, 1), External(3));
    let next = (site(1, 1), External(3));
    for second in [1, 2, 3] {
        let inputs = [2, second].map(|n| {
            [
                (R(B), 0),
                (R(C), n),
                (R(D), 192),
                (R(E), 0),
                (R(H), 128),
                (R(L), 0),
            ]
        });
        let entries = inputs.each_ref().map(|values| ImageEntry {
            point: 0,
            locations: &regs,
            inputs: values,
        });
        for r in [1, 3] {
            for w in [1, 2, 3, 4] {
                let policy = Policy {
                    readable: &[ByteSpan::new(0x8000, r).unwrap()],
                    writable: &[ByteSpan::new(0xc000, w).unwrap()],
                    protected: &[],
                };
                for (i, exits) in [&[next, first][..], &[first], &[first, next, next]]
                    .into_iter()
                    .enumerate()
                {
                    let answer = image.verify_repeat_complete(
                        &entries,
                        &policy,
                        &ImageContract {
                            exits,
                            old_reads: &[],
                        },
                    );
                    rows.check("copyEntries", &[second, r, w, i as u32], verdict(answer));
                }
            }
        }
    }
    let decode = |bytes: &[u8]| z80::decode_bytes(bytes).unwrap().into_instruction();
    let code = [
        (0, decode(&[0xfe, 0])),
        (2, decode(&[0xc2, 32, 0])),
        (5, decode(&[0x12])),
    ];
    let image = Image::<Z80>::new(&code).prepare().unwrap();
    for a in [0, 1, 2] {
        let inputs = [(R(A), a)];
        let entry = |values| ImageEntry {
            point: 0,
            locations: &[R(A)],
            inputs: values,
        };
        let entries = [
            entry(&[(R(A), 1)]),
            entry(if a == 2 { &[] } else { &inputs }),
        ];
        for mask in 0..4 {
            let mut exits = vec![(site(0, 1), External(32)), (site(0, 2), External(6))];
            if mask & 1 != 0 {
                exits.push((site(1, 2), External(6)));
            }
            if mask & 2 != 0 {
                exits.push((site(1, 1), External(32)));
            }
            let result = image.verify_guarded_complete(
                &entries,
                &Policy::default(),
                &ImageContract {
                    exits: &exits,
                    old_reads: &[],
                },
            );
            rows.check("guardedEntries", &[a, mask], verdict(result));
        }
    }
}
