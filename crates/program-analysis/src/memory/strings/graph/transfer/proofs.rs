//! Independent conditions from NEC U11301E pp. 25–36, 69–71.
//! A definitive answer must hold for every value of each omitted input.
use super::*;
// No prefix boxes are constructed. Keep the recursive drop of all possible
// instruction trees out of these non-allocating selector checks.
use std::mem::ManuallyDrop;

#[kani::proof]
#[kani::unwind(5)]
fn string_branch_directions() {
    let selector: u8 = kani::any();
    kani::assume((0x70..=0x7f).contains(&selector) || (0xe0..=0xe3).contains(&selector));
    let op = ManuallyDrop::new(match selector {
        0xe0 => I::Loop {
            condition: LoopCondition::NotEqual,
            target: 0,
        },
        0xe1 => I::Loop {
            condition: LoopCondition::Equal,
            target: 0,
        },
        0xe2 => I::Loop {
            condition: LoopCondition::Always,
            target: 0,
        },
        0xe3 => I::Jcc {
            cond: Condition::Cxz,
            target: 0,
        },
        _ => I::Jcc {
            cond: Condition::from_jcc_index(selector & 15).unwrap(),
            target: 0,
        },
    });
    let cx: u16 = kani::any();
    let z: bool = kani::any();
    let c: bool = kani::any();
    let visible = kani::any::<bool>().then_some(cx);
    let status = Status {
        dir: Direction::Forward,
        zero: kani::any::<bool>().then_some(z),
        carry: kani::any::<bool>().then_some(c),
    };
    let actual = status.branch(&op, visible);
    // Decrement leaves zero only at an incoming count of one.
    let expected = match selector {
        0xe0 => cx != 1 && !z,
        0xe1 => cx != 1 && z,
        0xe2 => cx != 1,
        0xe3 => cx == 0,
        0x72 => c,
        0x73 => !c,
        0x74 => z,
        0x75 => !z,
        0x76 => z || c,
        0x77 => !(z || c),
        _ => {
            assert!(actual.is_none());
            return;
        }
    };
    if let Some(taken) = actual {
        assert_eq!(taken, expected);
    } else {
        assert!(visible.is_none() || status.zero.is_none() || status.carry.is_none());
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn string_counter_views_and_index_step() {
    let cx: u16 = kani::any();
    let si: u16 = kani::any();
    let di: u16 = kani::any();
    let end = Exit {
        cx,
        si: Some(si),
        di: Some(di),
        flags: Flags::Unchanged,
    };
    let n = u32::from(cx);
    assert_eq!(project(end, &L::Register16(W::CX)), Some(n));
    assert_eq!(project(end, &L::Register8(Register8::CL)), Some(n % 256));
    assert_eq!(project(end, &L::Register8(Register8::CH)), Some(n / 256));
    assert_eq!(project(end, &L::Register16(W::SI)), Some(u32::from(si)));
    assert_eq!(project(end, &L::Register16(W::DI)), Some(u32::from(di)));
    let selector: u8 = kani::any();
    kani::assume((0xa4..=0xa7).contains(&selector) || (0xaa..=0xaf).contains(&selector));
    let op = ManuallyDrop::new(match selector {
        0xa4 => I::Movsb,
        0xa5 => I::Movsw,
        0xa6 => I::Cmpsb,
        0xa7 => I::Cmpsw,
        0xaa => I::Stosb,
        0xab => I::Stosw,
        0xac => I::Lodsb,
        0xad => I::Lodsw,
        0xae => I::Scasb,
        _ => I::Scasw,
    });
    let width = 1 + u32::from(selector % 2);
    let initial = u32::from(si);
    assert_eq!(
        scalar_index(&op, Direction::Forward, si),
        Some((initial + width) % 65536)
    );
    assert_eq!(
        scalar_index(&op, Direction::Backward, si),
        Some((initial + 65536 - width) % 65536)
    );
}

// NEC U11301E CMPBK/CMPM. Probe each abstract final ordering by an
// independent unsigned subtraction. A zero count can retain an arbitrary
// incoming pair, including ZF=CF=1.
#[kani::proof]
#[kani::unwind(5)]
fn compared_outcomes() {
    let (a, b): (u16, u16) = kani::any();
    let (z, c): (bool, bool) = kani::any();
    let zero: Option<bool> = kani::any();
    let carry: Option<bool> = kani::any();
    let dir = if kani::any() {
        Direction::Forward
    } else {
        Direction::Backward
    };
    let before = Status {
        dir,
        zero: Some(z),
        carry: Some(c),
    };
    let mut retained = 0;
    before.outcomes(Flags::Unchanged, |s| {
        assert_eq!(s, before);
        retained += 1;
    });
    assert_eq!(retained, 1);

    let delta = i32::from(a) - i32::from(b);
    let allowed = zero.is_none_or(|v| v == (delta == 0)) && carry.is_none_or(|v| v == (delta < 0));
    let mut matches = 0;
    before.outcomes(Flags::Compared { zero, carry }, |s| {
        assert_eq!(s.dir, dir);
        let (eq, below) = (s.zero.unwrap(), s.carry.unwrap());
        assert!(!(eq && below));
        if (eq, below) == (delta == 0, delta < 0) {
            matches += 1;
        }
    });
    assert_eq!(matches, i32::from(allowed));
}
