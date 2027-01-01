use super::{Cursor, RegisterValue::*, RegisterValues};

#[kani::proof]
#[kani::unwind(4)]
fn refine_endpoints() {
    let base: Option<u32> = kani::any();
    let stride: u32 = kani::any();
    let min: u32 = kani::any();
    let max: u32 = kani::any();
    kani::assume(min <= max && stride != 0);
    let mut cursor = Cursor::new(&(0u8, 1, stride));
    cursor.base = base;
    let mut values = RegisterValues::new(vec![(0, Unknown), (1, UnsignedRange { min, max })]);
    cursor.refine(&mut values);
    // The largest u32 product plus any u32 still fits in u64.
    let expected = base.and_then(|b| {
        let addr = |i| u32::try_from(u64::from(b) + u64::from(i) * u64::from(stride)).ok();
        Some(addr(min)?..=addr(max)?)
    });
    assert_eq!(values.get(&0).unsigned_range(), expected);
    assert_eq!(values.get(&1), UnsignedRange { min, max });
}

#[kani::proof]
#[kani::unwind(4)]
fn join_and_return() {
    let a: Option<u32> = kani::any();
    let b: Option<u32> = kani::any();
    let stride: u32 = kani::any();
    kani::assume(stride != 0);
    let mut left = Cursor::new(&(0u8, 1, stride));
    let mut right = left.clone();
    left.base = a;
    right.base = b;
    left.join(&right);
    let common = a.filter(|_| a == b);
    assert_eq!(left.base, common);

    let p: Option<u32> = kani::any();
    let i: Option<u32> = kani::any();
    let outputs = RegisterValues::new(vec![(0, p.into()), (1, i.into())]);
    let keep_p: bool = kani::any();
    let keep_i: bool = kani::any();
    left.resume(
        &[if keep_p { 0 } else { 2 }, if keep_i { 1 } else { 3 }],
        &outputs,
    );
    let observed = p
        .zip(i)
        .map(|(p, i)| (i128::from(p) - i128::from(i) * i128::from(stride)) as u32);
    assert_eq!(left.base, if keep_p && keep_i { common } else { observed });
}

// Use the real PS1 effects and transfer function. With no fresh concrete
// pair a load or replacement must not be mistaken for a constant increment.
#[cfg(feature = "psx-r3000a-core")]
#[kani::proof]
#[kani::unwind(6)]
fn psx_step() {
    use psx_r3000a::{Instruction as I, Location::Gpr, PsxR3000A, Register as R};
    use typed_isa_core::{PathStep, StaticSemantics};
    let base: u32 = kani::any();
    let immediate: i16 = kani::any();
    let pointer: bool = kani::any();
    let rt = if pointer { R::T0 } else { R::T1 };
    let check = |op, expected| {
        let mut cursor = Cursor::new(&(Gpr(R::T0), Gpr(R::T1), 12));
        cursor.base = Some(base);
        let facts = PsxR3000A::semantics(&op, &4).unwrap();
        let step = PathStep::<PsxR3000A> {
            index: 1,
            instruction: &op,
            point: &4,
            semantics: &facts,
            slot_owner: Some(0),
            successors: &[2],
        };
        cursor.advance(&step, &RegisterValues::new(vec![]));
        assert_eq!(cursor.base, expected);
    };
    let change = i64::from(immediate) * if pointer { 1 } else { -12 };
    check(
        I::Addiu {
            rt,
            rs: rt,
            immediate,
        },
        Some((i64::from(base) + change) as u32),
    );
    check(
        I::Addiu {
            rt,
            rs: R::A0,
            immediate,
        },
        None,
    );
    check(
        I::Lw {
            rt,
            base: R::A1,
            offset: 0,
        },
        None,
    );
    check(I::nop(), Some(base));
}
