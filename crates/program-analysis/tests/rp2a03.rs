use program_analysis::{Definition, RegisterAnalysis};
use rp2a03::{
    Location::{Register, Status},
    RegisterLocation::{Accumulator as A, StackPointer as S, X, Y},
    Rp2A03,
    StatusLocation::InterruptDisable,
    decode_bytes,
};

fn analyze(bytes: &[&[u8]]) -> RegisterAnalysis<Rp2A03> {
    let mut code = Vec::new();
    let mut pc = 0xc100;
    for b in bytes {
        code.push((pc, decode_bytes(b).unwrap()));
        pc += b.len() as u16;
    }
    RegisterAnalysis::analyze(
        &code,
        0xc100,
        &[
            Register(A),
            Register(X),
            Register(Y),
            Register(S),
            Status(InterruptDisable),
        ],
    )
    .unwrap()
}

#[test]
fn reset_values_follow_transfers_and_wrap_in_their_own_byte() {
    let f = analyze(&[
        &[0x78],
        &[0xa2, 0xff],
        &[0x9a],
        &[0xe8],
        &[0x8e, 0, 0x20],
        &[0x8a],
        &[0xa8],
        &[0x88],
        &[0x98],
        &[0xaa],
        &[0xca],
        &[0xba],
        &[0x40],
    ]);
    let after = |i, r| f.after(i, &Register(r)).unwrap().constant;
    assert_eq!(f.uses(Definition::Write(1), &Register(X)), Some(vec![2, 3]));
    assert_eq!(f.before(4, &Register(X)).unwrap().constant, Some(0));
    assert_eq!(after(4, S), Some(255));
    assert_eq!(after(6, Y), Some(0));
    assert_eq!(after(8, A), Some(255));
    assert_eq!(after(10, X), Some(254));
    assert_eq!(after(11, X), Some(255));
    assert_eq!(after(12, S), Some(2));
    assert_eq!(
        f.before(12, &Status(InterruptDisable)).unwrap().constant,
        Some(1)
    );
    assert_eq!(
        f.after(12, &Status(InterruptDisable)).unwrap().constant,
        None
    );
}

#[test]
fn stack_contents_and_unstable_results_are_not_constants() {
    let f = analyze(&[
        &[0xa2, 0],
        &[0x9a],
        &[0xa9, 7],
        &[0x48],
        &[0x68],
        &[0xa0, 3],
        &[0xc8],
        &[0xa4, 1],
        &[0xa9, 9],
        &[0xab, 0xff],
        &[0],
    ]);
    let after = |i, r| f.after(i, &Register(r)).unwrap().constant;
    assert_eq!(after(3, S), Some(255));
    assert_eq!(after(4, S), Some(0));
    assert_eq!(after(4, A), None);
    assert_eq!(after(6, Y), Some(4));
    assert_eq!(after(7, Y), None);
    assert_eq!(after(9, A), None);
    assert_eq!(after(9, X), None);
    assert_eq!(after(10, S), Some(253));
}

#[test]
fn join_keeps_only_agreement_and_calls_do_not_assume_preservation() {
    for value in [0, 1] {
        let f = analyze(&[
            &[0xa9, 0],
            &[0xd0, 2],
            &[0xa9, value],
            &[0x8d, 0, 0x80],
            &[0x20, 0, 0x90],
            &[0x8d, 1, 0x80],
        ]);
        let store = f
            .graph()
            .facts()
            .instructions()
            .iter()
            .position(|i| i.point == 0xc106)
            .unwrap();
        assert_eq!(
            f.before(store, &Register(A)).unwrap().constant,
            (value == 0).then_some(0)
        );
        assert!(
            f.graph()
                .facts()
                .instructions()
                .iter()
                .all(|i| i.point != 0xc10c)
        );
    }
}
