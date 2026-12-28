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
    let fr = if kani::any() {
        StatusFr::One
    } else {
        StatusFr::Zero
    };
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
    let mut writes = Vec::with_capacity(3);
    instruction_accesses(&to, fr, &mut writes, &mut Vec::new());
    assert_eq!(writes_status(&writes), field == 12);
    let changed = |register| {
        writes
            .iter()
            .any(|a| a.kind == AccessKind::Write && a.location == Location::Cp0(register))
    };
    assert_eq!(changed(cp), !matches!(field, 1 | 8 | 15 | 27));
    assert_eq!(changed(Cp0Register::Random), field == 6);
    assert_eq!(changed(Cp0Register::Cause), field == 11 || field == 13);
    let mut reads = Vec::with_capacity(2);
    instruction_accesses(&from, fr, &mut reads, &mut Vec::new());
    assert!(!writes_status(&reads));
}
