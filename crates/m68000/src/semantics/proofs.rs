//! MC68000PRM Table 3-19. Pack the decisions for all 16 NZVC
//! assignments and inspect one possible input bit at a time.
use super::*;

#[kani::proof]
#[kani::unwind(6)]
fn condition_codes() {
    use Condition::*;
    use ConditionCode as Flag;
    const C: u16 = 0xaaaa;
    const V: u16 = 0xcccc;
    const Z: u16 = 0xf0f0;
    const N: u16 = 0xff00;
    let (selected, distance, set) = [
        (Flag::Carry, 1, C),
        (Flag::Overflow, 2, V),
        (Flag::Zero, 4, Z),
        (Flag::Negative, 8, N),
    ][kani::any::<usize>() & 3];
    let check = |condition, truth: u16| {
        let needed = (truth ^ (truth >> distance)) & !set != 0;
        let mut accesses = Vec::with_capacity(3);
        read_condition(&mut accesses, condition);
        let mut present = false;
        for a in &accesses {
            assert_eq!(a.kind, AccessKind::Read);
            assert_eq!(a.occurrence, AccessOccurrence::Always);
            let Location::ConditionCode(f) = a.location else {
                panic!("expected condition code")
            };
            assert_ne!(f, Flag::Extend);
            present |= f == selected;
        }
        assert_eq!(present, needed);
    };
    check(True, u16::MAX);
    check(False, 0);
    check(High, !C & !Z);
    check(LowOrSame, C | Z);
    check(CarryClear, !C);
    check(CarrySet, C);
    check(NotEqual, !Z);
    check(Equal, Z);
    check(OverflowClear, !V);
    check(OverflowSet, V);
    check(Plus, !N);
    check(Minus, N);
    check(GreaterOrEqual, !(N ^ V));
    check(LessThan, N ^ V);
    check(GreaterThan, !Z & !(N ^ V));
    check(LessOrEqual, Z | (N ^ V));
}

// MC68000PRM §§2.2.3–6. Compare the second address to the result
// of executing each update in order, for arbitrary incoming bits.
#[kani::proof]
fn updated_operands() {
    use EffectiveAddress::*;
    let r = crate::AddressRegister::ALL[kani::any::<usize>() & 7];
    let at = AnalysisPoint::new(
        CodeLocation::new(0),
        match kani::any::<u8>() & 3 {
            0 => PrivilegeMode::Supervisor,
            1 => PrivilegeMode::User,
            _ => PrivilegeMode::Unknown,
        },
    );
    let n = [1u8, 2, 4, 1][kani::any::<usize>() & 3];
    let before: u32 = kani::any();
    let step = if r == crate::AddressRegister::A7 && n == 1 {
        2
    } else {
        u32::from(n)
    };
    let post: bool = kani::any();
    let src = if post {
        AddressPostincrement(r)
    } else {
        AddressPredecrement(r)
    };
    let updated = if post {
        before.wrapping_add(step)
    } else {
        before.wrapping_sub(step)
    };
    let displacement: i16 = kani::any();
    let index = IndexRegister {
        register: Register::Address(r),
        size: if kani::any() {
            crate::IndexSize::Word
        } else {
            crate::IndexSize::Long
        },
    };
    let idx = if index.size == crate::IndexSize::Word {
        updated as i16 as i32 as u32
    } else {
        updated
    };
    let (dst, expected) = match kani::any::<u8>() & 3 {
        0 => (AddressPostincrement(r), updated),
        1 => (AddressPredecrement(r), updated.wrapping_sub(step)),
        2 => (
            AddressDisplacement {
                register: r,
                displacement,
            },
            updated.wrapping_add(displacement as u32),
        ),
        _ => (
            AddressIndex {
                register: r,
                index,
                displacement: displacement as i8,
            },
            updated
                .wrapping_add(idx)
                .wrapping_add(displacement as i8 as u32),
        ),
    };
    let Some(MemoryAddress::AfterUpdate {
        updated: changed,
        base,
        change,
        index: ix,
        displacement: d,
    }) = operands::after_update(at, src, dst, n)
    else {
        panic!("repeated address must observe the first update");
    };
    assert_eq!(changed, at.address_register(r));
    assert_eq!(base, changed);
    let b = before.wrapping_add(change as u32);
    let offset = if let Some(i) = ix {
        assert_eq!(i, index);
        match i.size {
            crate::IndexSize::Word => (b << 16) as i32 >> 16,
            crate::IndexSize::Long => b as i32,
        }
    } else {
        0
    };
    assert_eq!(
        b.wrapping_add(offset as u32).wrapping_add(d as u32),
        expected
    );
}
