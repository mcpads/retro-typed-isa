//! Toshiba CPU900H-43/44/57/58/119/123/127. Symbolic checks for typed
//! effects. Public byte-to-effect tests also exercise instruction selection.
use super::*;

// CPU900H-43/44. TlcsGuards.branch_update_agreement derives the
// admission rule from the bus addresses of the two possible updates.
#[kani::proof]
fn branch_updates() {
    use DestinationMemoryInstruction::{Call, Jump, LoadImmediateByte};

    let selector: u8 = kani::any();
    let register = GeneralRegister::new(selector & 0xfc);
    let step = crate::Step::from_code(selector & 3);
    assert_eq!(register.is_ok(), selector < 0x40 || selector >= 0xd0);
    assert_eq!(step.is_some(), selector & 3 != 3);
    let (Ok(register), Some(step)) = (register, step) else {
        return;
    };
    let distance = 1i32 << (selector & 3);
    assert_eq!(i32::from(step.bytes()), distance);
    let mode = kani::any::<u8>() & 3;
    let (destination, delta) = match mode {
        0 => (OperandAddress::Register(register), 0),
        1 => (OperandAddress::PostIncrement { register, step }, distance),
        2 => (OperandAddress::PreDecrement { register, step }, -distance),
        _ => (OperandAddress::Direct8(selector), 0),
    };
    let cc = kani::any::<u8>() & 15;
    let condition = Condition::from_code(cc);
    assert_eq!(condition as u8, cc);
    let check = |instruction| {
        check_effects(&Instruction::DestinationMemory(
            DestinationMemoryOperation {
                destination,
                instruction,
            },
        ))
    };
    let result = check(if kani::any() {
        Call(condition)
    } else {
        Jump(condition)
    });
    if delta == 0 || cc == 8 {
        assert!(result.is_ok());
    } else {
        assert!(
            matches!(result, Err(SemanticError::UnresolvedBranchUpdate { condition: c }) if c as u8 == cc)
        );
    }
    assert!(check(LoadImmediateByte(0)).is_ok());
}

#[kani::proof]
fn guarded_call() {
    let cc = kani::any::<u8>() & 15;
    let next =
        AnalysisPoint::with_current_bank(kani::any::<u32>() & 0xff_ffff, kani::any::<u8>() & 3);
    let address: u16 = kani::any();
    let flow = conditional_indirect_transfer(
        Condition::from_code(cc),
        OperandAddress::Direct16(address),
        next,
        true,
    );
    assert_eq!(flow.fallthrough, (cc != 8).then_some(next));
    match flow.action {
        ControlAction::Continue => assert_eq!(cc, 0),
        ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(p),
            return_site,
        } => {
            assert!(cc != 0);
            assert_eq!(return_site, next);
            assert_eq!(p.location, u32::from(address));
            assert_eq!(p.current_bank, next.current_bank);
        }
        _ => panic!("unexpected call action"),
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn stack_transfer() {
    let len = if kani::any() {
        1
    } else if kani::any() {
        2
    } else if kani::any() {
        4
    } else {
        6
    };
    let when = if kani::any() {
        AccessOccurrence::Always
    } else {
        AccessOccurrence::Conditional
    };
    let kind = if kani::any() {
        AccessKind::Read
    } else {
        AccessKind::Write
    };
    let mut facts = Vec::with_capacity(3);
    stack_access(&mut facts, len, kind, when);
    assert_eq!(facts.len(), 3);
    let mut found = 0;
    for a in &facts {
        assert_eq!(a.occurrence, when);
        match a.location {
            Location::Implicit(ImplicitState::StackPointer) => {
                found |= if a.kind == AccessKind::Write { 1 } else { 2 }
            }
            Location::Memory(m) => {
                assert_eq!(a.kind, kind);
                assert_eq!(m.byte_len, len);
                let start = if kind == AccessKind::Read {
                    0
                } else {
                    -i32::from(len)
                };
                assert_eq!(m.stack_offset(), Some(start));
                found |= 4;
            }
            _ => panic!("unexpected stack effect"),
        }
    }
    assert_eq!(found, 7);
}

// CPU900H-46. Compare the actual byte enumeration to half-open
// intervals. The relation is independent of the separate selector gate.
#[kani::proof]
#[kani::unwind(5)]
fn control_views() {
    let view = || {
        let code: u8 = kani::any();
        let (size, width) = match kani::any::<u8>() {
            0 => (OperandSize::Byte, 1),
            1 => (OperandSize::Word, 2),
            _ => (OperandSize::Long, 4),
        };
        let start = u16::from(code);
        (control_location(code, size), start, start + width)
    };
    let (a, x, y) = view();
    let (b, l, r) = view();
    let expected = if x == l && y == r {
        StorageRelation::Same
    } else if y <= l || r <= x {
        StorageRelation::Disjoint
    } else {
        StorageRelation::Overlapping
    };
    assert_eq!(storage_relation(&a, &b), expected);
}

// TMP95C061B §3.2. Compare the interval formula with A0..A23
// on every pair of bytes in two arbitrary direct transfers.
#[kani::proof]
#[kani::unwind(5)]
fn data_bus() {
    let transfer = || {
        let addr = kani::any::<u32>() & 0xffffff;
        let len = if kani::any() {
            1u8
        } else if kani::any() {
            2
        } else {
            4
        };
        let [(x, first), (y, second)] = data_parts(addr, len);
        assert_eq!(first + second, len);
        assert_ne!(first, 0);
        assert!(x + u32::from(first) <= 0x1000000);
        assert!(y + u32::from(second) <= 0x1000000);
        let i = kani::any::<u8>() % len;
        let byte = if i < first {
            x + u32::from(i)
        } else {
            y + u32::from(i - first)
        };
        assert_eq!(byte, (addr + u32::from(i)) % 0x1000000);
        (addr, len)
    };
    let (x, n) = transfer();
    let (y, m) = transfer();
    let mut shared = 0u8;
    for i in 0..n {
        for j in 0..m {
            if (x + u32::from(i)) % 0x1000000 == (y + u32::from(j)) % 0x1000000 {
                shared += 1;
            }
        }
    }
    let expected = if shared == 0 {
        StorageRelation::Disjoint
    } else if shared == n && shared == m {
        StorageRelation::Same
    } else {
        StorageRelation::Overlapping
    };
    assert_eq!(data_relation(x, n, y, m), expected);
}

// CPU900H §§3.2.3–4. Number the active status word from bit zero
// and put the alternate byte outside it. Compare every pair by sets.
#[kani::proof]
#[kani::unwind(5)]
fn flag_views() {
    use Location::*;
    use StorageRelation::*;
    let views = [
        (Status, 0xffffu32),
        (Flags, 0xff),
        (AlternateFlags, 0xff0000),
        (SignFlag, 0x80),
        (ZeroFlag, 0x40),
        (HalfCarryFlag, 0x10),
        (ParityOverflowFlag, 4),
        (SubtractFlag, 2),
        (CarryFlag, 1),
    ];
    let i: u8 = kani::any();
    let j: u8 = kani::any();
    kani::assume(i < 9 && j < 9);
    let (a, m) = views[i as usize];
    let (b, n) = views[j as usize];
    let relation = if m == n {
        Same
    } else if m & n == 0 {
        Disjoint
    } else {
        Overlapping
    };
    assert_eq!(storage_relation(&a, &b), relation);
    assert_eq!(a.is_flag_bit(), m.is_power_of_two());
}
