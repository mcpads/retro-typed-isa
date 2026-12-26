//! MOS MCS6500 Programming Manual, indexing, page-one stack and
//! double indirection. The address tests use independently chosen bytes.
use program_analysis::{AnalysisError, ByteSpan, RegisterAnalysis, alignment::Error};
use rp2a03::{
    Location::Register,
    RegisterLocation::{StackPointer as S, X, Y},
    Rp2A03, decode_bytes,
};
use typed_isa_core::AccessKind::{self, Read, Write};

fn program(input: &[&[u8]]) -> Vec<(u16, rp2a03::Instruction)> {
    let mut pc = 0x8000;
    input
        .iter()
        .map(|bytes| {
            let at = pc;
            pc += bytes.len() as u16;
            (at, decode_bytes(bytes).unwrap())
        })
        .collect()
}

fn analyze(input: &[&[u8]]) -> RegisterAnalysis<Rp2A03> {
    RegisterAnalysis::analyze(
        &program(input),
        0x8000,
        &[Register(X), Register(Y), Register(S)],
    )
    .unwrap()
}

type Transfer = (AccessKind, Result<(u32, u32), Error>);

fn view(a: &RegisterAnalysis<Rp2A03>, i: usize) -> Vec<Transfer> {
    a.memory_operands(i)
        .unwrap()
        .iter()
        .map(|op| (op.source.kind, op.bytes.map(|s| (s.first(), s.last()))))
        .collect()
}

#[test]
fn x_and_y_address_wrap_depends_on_the_selected_mode() {
    let a = analyze(&[
        &[0xa2, 2],
        &[0xa0, 3],
        &[0x95, 0xff],
        &[0x96, 0xff],
        &[0x9d, 0xff, 0x12],
        &[0x99, 0xff, 0xff],
        &[0xfe, 0xff, 0xff],
    ]);
    assert!(view(&a, 0).is_empty());
    for (i, byte) in [(2, 1), (3, 2), (4, 0x1301), (5, 2)] {
        assert_eq!(view(&a, i), [(Write, Ok((byte, byte)))]);
    }
    assert_eq!(view(&a, 6), [(Read, Ok((1, 1))), (Write, Ok((1, 1)))]);
    assert!(a.memory_operands(7).is_none());
}

#[test]
fn each_entry_checks_the_write_after_an_indexed_read_wraps() {
    use program_analysis::memory::{
        EntryErrors, Image, ImageEntry, MappedError, Policy, StorageTarget, StorageWindow,
    };
    let code = program(&[&[0xfe, 0xff, 0xff]]); // INC $FFFF,X
    let image = Image::<Rp2A03>::new(&code).prepare().unwrap();
    let tracked = [Register(X)];
    let inputs = [1, 2].map(|x| [(Register(X), x)]);
    let entries = inputs.each_ref().map(|inputs| ImageEntry {
        point: 0x8000,
        locations: &tracked,
        inputs,
    });
    let low = ByteSpan::new(0, 2).unwrap();
    let mirror = ByteSpan::new(0x1001, 1).unwrap();
    let policy = Policy {
        readable: &[low],
        writable: &[low],
        protected: &[mirror],
    };
    image.verify_entries(&entries, &policy).unwrap();
    // Only the second X value reaches the protected byte via its low view.
    let windows = [
        StorageWindow {
            logical: ByteSpan::new(0x8000, 3).unwrap(),
            space: 1,
            offset: 0,
        },
        StorageWindow {
            logical: low,
            space: 0,
            offset: 0,
        },
        StorageWindow {
            logical: mirror,
            space: 0,
            offset: 1,
        },
    ];
    let mapped = image.map_storage(&windows, &policy).unwrap();
    let EntryErrors::Failed(errors) = mapped.verify_entries(&entries).unwrap_err() else {
        panic!("expected a write through the protected alias");
    };
    assert!(matches!(
        errors.as_slice(),
        [(
            1,
            MappedError::Alias {
                input: 0,
                operand: 1,
                address: 1,
                alias: 0x1001,
                target: StorageTarget::Protected(0),
            }
        )]
    ));
}

#[test]
fn pointer_reads_do_not_supply_the_final_address() {
    let a = analyze(&[
        &[0xa2, 2],
        &[0x81, 0xfd],
        &[0xb1, 0xff],
        &[0x13, 0xfe],
        &[0x6c, 0xff, 0x12],
    ]);
    for (i, k) in [(1, Write), (2, Read)] {
        assert_eq!(
            view(&a, i),
            [
                (Read, Ok((255, 255))),
                (Read, Ok((0, 0))),
                (k, Err(Error::Unresolved))
            ]
        );
    }
    // SLO ($fe),Y fetches one pointer before both memory effects.
    assert_eq!(
        view(&a, 3),
        [
            (Read, Ok((254, 255))),
            (Read, Err(Error::Unresolved)),
            (Write, Err(Error::Unresolved))
        ]
    );
    assert_eq!(
        view(&a, 4),
        [(Read, Ok((0x12ff, 0x12ff))), (Read, Ok((0x1200, 0x1200)))]
    );
}

#[test]
fn push_pull_and_brk_wrap_inside_page_one() {
    let a = analyze(&[
        &[0xa2, 0],
        &[0x9a],
        &[0x48],
        &[0x48],
        &[0x68],
        &[0x68],
        &[0],
    ]);
    for (i, k, n) in [
        (2, Write, 0x100),
        (3, Write, 0x1ff),
        (4, Read, 0x1ff),
        (5, Read, 0x100),
    ] {
        assert_eq!(view(&a, i), [(k, Ok((n, n)))]);
    }
    assert_eq!(
        view(&a, 6),
        [
            (Write, Ok((0x100, 0x100))),
            (Write, Ok((0x1ff, 0x1ff))),
            (Write, Ok((0x1fe, 0x1fe))),
            (Read, Ok((0xfffe, 0xffff)))
        ]
    );
}

#[test]
fn known_indices_are_required_and_unstable_high_byte_stores_stay_unresolved() {
    let a = analyze(&[
        &[0x95, 0x12],
        &[0xa2, 1],
        &[0xa0, 2],
        &[0x9c, 0xff, 0x12],
        &[0x9e, 0xff, 0x12],
        &[0x9f, 0xff, 0x12],
        &[0x9b, 0xff, 0x12],
        &[0x93, 0xff], // AHX ($ff),Y
    ]);
    assert_eq!(view(&a, 0), [(Write, Err(Error::Unresolved))]);
    for i in 3..7 {
        assert_eq!(view(&a, i), [(Write, Err(Error::Unsupported))]);
    }
    assert_eq!(
        view(&a, 7),
        [
            (Read, Ok((255, 255))),
            (Read, Ok((0, 0))),
            (Write, Err(Error::Unsupported)),
        ]
    );
}

#[test]
fn the_caller_can_bind_byte_indices_and_s_but_cannot_truncate_them() {
    let code = program(&[&[0x96, 0xff], &[0x60]]);
    let run = |s| {
        RegisterAnalysis::<Rp2A03>::analyze_with_inputs(
            &code,
            0x8000,
            &[Register(Y), Register(S)],
            &[(Register(Y), 1), (Register(S), s)],
        )
    };
    assert!(matches!(run(256), Err(AnalysisError::Input(1))));
    let a = run(254).unwrap();
    assert_eq!(
        a.memory_operands(0).unwrap()[0].bytes,
        Ok(ByteSpan::new(0, 1).unwrap())
    );
    assert_eq!(
        view(&a, 1),
        [(Read, Ok((511, 511))), (Read, Ok((256, 256)))]
    );
}
