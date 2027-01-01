//! VR4300 manual section 7. A read of CP0 Status preserves FR. An
//! unqualified write to register 12 invalidates the selected profile.
use super::*;

#[kani::proof]
#[kani::unwind(5)]
fn coprocessor_slot() {
    let field = kani::any::<u8>() & 31;
    let cp = Cp0Register::from_field(field);
    assert_eq!(cp.is_some(), matches!(field, 0..=6 | 8..=20 | 26..=30));
    let Some(cp) = cp else { return };
    let r = GeneralRegister::new(kani::any::<u8>() & 31).unwrap();
    let doubleword = kani::any();
    let to = Instruction::MoveToCp0 {
        source: r,
        destination: cp,
        doubleword,
    };
    let from = Instruction::MoveFromCp0 {
        source: cp,
        destination: r,
        doubleword,
    };
    let permitted = !doubleword || matches!(field, 2 | 3 | 4 | 8 | 10 | 14 | 20 | 30);
    assert_eq!(validate_cp0_width(&to).is_ok(), permitted);
    assert_eq!(validate_cp0_width(&from).is_ok(), permitted);
    if !permitted {
        return;
    }
    let selected = 1u32 << field;
    let input = match field {
        4 | 13 | 20 => selected, // Context, Cause and XContext preserve fields
        11 => 1 << 13,           // timer acknowledgement preserves other pending inputs
        _ => 0,
    };
    let output = match field {
        1 | 8 | 15 | 27 => 0,
        6 => selected | (1 << 1),   // Wired also resets Random
        11 => selected | (1 << 13), // Compare also acknowledges IP7
        _ => selected,
    };
    // The same borrowed slice is appended by both FR profiles.
    with_cp0_transfer(&to, |events| {
        assert_eq!(writes_status(events), field == 12);
        assert_eq!(cp0_masks(events, r, AccessKind::Read), (input, output));
    });
    with_cp0_transfer(&from, |events| {
        assert!(!writes_status(events));
        assert_eq!(cp0_masks(events, r, AccessKind::Write), (selected, 0));
    });
}

fn cp0_masks(
    events: &[LocationAccess<Location>],
    r: GeneralRegister,
    direction: AccessKind,
) -> (u32, u32) {
    let mut input = 0;
    let mut output = 0;
    let mut gpr = false;
    for a in events {
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        match a.location {
            Location::Cp0(cp) => {
                let mask = match a.kind {
                    AccessKind::Read => &mut input,
                    AccessKind::Write => &mut output,
                };
                let bit = 1u32 << cp.index();
                assert_eq!(*mask & bit, 0);
                *mask |= bit;
            }
            Location::GeneralRegister(actual) => {
                assert!(!gpr);
                assert_eq!(actual, r);
                assert_eq!(a.kind, direction);
                gpr = true;
            }
            _ => panic!("unexpected CP0 transfer operand"),
        }
    }
    assert_eq!(gpr, r != GeneralRegister::ZERO);
    (input, output)
}

// NEC U10504E pp. 369, 434. Predicates govern execution, but cannot
// make the encoded jump or branch valid in another branch's slot.
#[kani::proof]
fn equality_branch_placement_and_annulment() {
    let location = 0x8000_0004;
    let next = AnalysisPoint::new(location + 4);
    let after = AnalysisPoint::new(location + 8);
    let target = (location as i64 + 4 + 4 * i64::from(kani::any::<i16>())) as u64;
    let left = kani::any::<u8>() & 31;
    let right = kani::any::<u8>() & 31;
    let equal: bool = kani::any();
    let likely: bool = kani::any();
    let branch = Instruction::EqualityBranch {
        condition: if equal {
            crate::EqualityCondition::Equal
        } else {
            crate::EqualityCondition::NotEqual
        },
        likely,
        target,
        left: GeneralRegister::new(left).unwrap(),
        right: GeneralRegister::new(right).unwrap(),
    };
    let flow = control_flow(&branch, next, after);
    let execution = if !likely || (left == right && equal) {
        Some(DelaySlotExecution::Always)
    } else if left != right {
        Some(DelaySlotExecution::WhenTransferOccurs)
    } else {
        None
    };
    assert_eq!(
        flow.delay_slot.map(|s| (s.point, s.execution)),
        execution.map(|e| (next, e))
    );
    assert_eq!(flow.fallthrough, (left != right || !equal).then_some(after));
    let owner = Instruction::Jump {
        link: kani::any(),
        target: 0x8000_1000,
    };
    assert_eq!(
        validate_slot(&owner, &branch, location),
        Err(SemanticError::IllegalDelaySlot {
            location,
            transfer: owner.form(),
            slot: branch.form()
        })
    );
    let eret = Instruction::Cp0(Cp0Operation::ReturnFromException);
    assert!(validate_slot(&branch, &eret, next.location).is_err());
    assert!(validate_slot(&branch, &Instruction::Synchronize, next.location).is_ok());
}
