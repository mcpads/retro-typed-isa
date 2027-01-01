//! M68000PRM MOVE and MOVEA bit fields, starting from big-endian words.
//! Check acceptance with every other register required, then require the
//! destination as well. Only a failure at RTS counts as a lost identity.
use super::Rows;
use m68000::{
    AddressRegister, AnalysisPoint, CodeLocation, DataRegister, PrivilegeMode, Register,
    verify_placed_program,
};
use program_analysis::frames::{Contract, Error, Violation, m68000::verify};
use typed_isa_core::PathError;

pub(super) fn compare(rows: &mut Rows) {
    let registers: Vec<_> = DataRegister::ALL
        .map(Register::Data)
        .into_iter()
        .chain(
            AddressRegister::ALL
                .into_iter()
                .take(7)
                .map(Register::Address),
        )
        .collect();
    let pc = CodeLocation::new(0x1000);
    for (bank, mode) in [PrivilegeMode::User, PrivilegeMode::Supervisor]
        .into_iter()
        .enumerate()
    {
        let at = AnalysisPoint::new(pc, mode);
        for (dest, r) in registers.iter().enumerate() {
            let other: Vec<_> = registers.iter().copied().filter(|s| s != r).collect();
            let to = ((dest as u16 & 7) << 9) | if dest < 8 { 0 } else { 0x40 };
            for (opcode, bytes, data) in [
                (0x103c, 1, 0x80u32),
                (0x303c, 2, 0x8001),
                (0x203c, 4, 0x9000_1234),
            ] {
                if bytes == 1 && matches!(r, Register::Address(_)) {
                    continue;
                }
                for saved in [false, true] {
                    let mut words = Vec::new();
                    if saved {
                        words.push(0x2f00 | dest as u16); // MOVE.L R,-(A7)
                    }
                    words.push(opcode | to);
                    if bytes == 4 {
                        words.push((data >> 16) as u16);
                    }
                    words.push(data as u16);
                    if saved {
                        words.push(0x201f | to); // MOVE[A].L (A7)+,R
                    }
                    words.push(0x4e75);
                    let image: Vec<_> = words.into_iter().flat_map(u16::to_be_bytes).collect();
                    let code: Vec<_> = verify_placed_program(&image, pc)
                        .unwrap()
                        .into_iter()
                        .map(|v| (v.location, v.instruction))
                        .collect();
                    let check = |preserves| {
                        verify(
                            &code,
                            at,
                            &Contract {
                                alignment: 2,
                                preserves,
                                returns: (),
                                calls: &[],
                            },
                        )
                    };
                    let peak = check(&other).unwrap().peak;
                    let ok = match check(&registers) {
                        Ok(_) => true,
                        Err(Error::Path(PathError::Rejected(i, Violation::Preserve(k))))
                            if i + 1 == code.len() && k == dest =>
                        {
                            false
                        }
                        result => panic!("unexpected frame result {result:?}"),
                    };
                    rows.check(
                        "immediate-move",
                        &[bank as u32, dest as u32, bytes, data, saved.into()],
                        [ok.into(), peak],
                    );
                }
            }
        }
    }
}
