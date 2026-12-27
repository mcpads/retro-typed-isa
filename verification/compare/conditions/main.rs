//! Compare raw predicate fields with independently stated branch decisions.
#[path = "../../predicates/arm.rs"]
mod arm;
mod arm_banks;
mod arm_branch;
mod classic;
mod flags;
mod mips;
#[path = "../nec.rs"]
mod nec;
#[path = "../placement.rs"]
mod placement;
mod power;
#[path = "../power_words.rs"]
mod power_words;
mod psx;
#[path = "../rows.rs"]
mod rows;
mod selectors;
mod superh;
mod x86;

use rows::Rows;

// This PC admits every signed short field without crossing an address seam.
// AddressCases separately exercises the checked and wrapping boundaries.
const PC: u32 = 0x1000;

fn target(d: i8, bias: i32, unit: i32) -> u32 {
    u32::try_from((PC as i32) + bias + i32::from(d) * unit).unwrap()
}

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    psx::compare(&mut rows);
    for cc in 0..15 {
        // ARM7TDMI has no encodable condition 15. Check every rotation
        // and immediate for each named condition, including aliases.
        let masks = rows.expected("arm-mov", &[cc]);
        let [mask] = masks.as_slice() else {
            panic!("expected one NZCV table")
        };
        assert_eq!(*mask, u32::from(arm::MASKS[cc as usize]));
        for field in 0..4096 {
            let decoded = arm::mov(cc, field);
            for flags in 0..16 {
                assert_eq!(
                    arm::taken(decoded, flags),
                    mask & (1 << flags) != 0,
                    "ARM MOV {cc} {field} {flags}"
                );
            }
        }
    }
    classic::compare(&mut rows);
    superh::compare(&mut rows);
    arm_branch::compare(&mut rows);
    for cc in 0..16 {
        x86::check(cc, flags::Expected::read(&mut rows, "jcc", cc));
        selectors::scc(cc, flags::Expected::read(&mut rows, "scc", cc));
        selectors::v810(cc, flags::Expected::read(&mut rows, "bcond", cc));
        selectors::tlcs(cc, flags::Expected::read(&mut rows, "tlcs", cc));
    }
    mips::compare(&mut rows);
    power::compare(&mut rows);
    rows.finish("condition");
}
