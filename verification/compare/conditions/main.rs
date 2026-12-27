//! Compare raw predicate fields with independently stated branch decisions.
#[path = "../../predicates/arm.rs"]
mod arm;
mod psx;
#[path = "../rows.rs"]
mod rows;

use rows::Rows;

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
    rows.finish("condition");
}
