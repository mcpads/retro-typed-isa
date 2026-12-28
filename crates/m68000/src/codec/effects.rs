//! Motorola M68000PRM MOVEM. The first extension bit is A7 on a
//! predecrement store, D0 on a postincrement load.
use super::*;

#[kani::proof]
#[kani::unwind(4)]
fn movem_masks() {
    let mask: u16 = kani::any();
    let bit = kani::any::<u8>() & 15;
    let ext = mask.to_be_bytes();
    let reg = if bit < 8 {
        Register::Data(DataRegister::ALL[usize::from(bit)])
    } else {
        Register::Address(AddressRegister::ALL[usize::from(bit - 8)])
    };
    let Instruction::MoveMultiple {
        registers: store, ..
    } = decode_group_4(0x48e7, &mut Reader::new(&ext)).unwrap()
    else {
        panic!("MOVEM.L predecrement")
    };
    let Instruction::MoveMultiple {
        registers: load, ..
    } = decode_group_4(0x4cdf, &mut Reader::new(&ext)).unwrap()
    else {
        panic!("MOVEM.L postincrement")
    };
    assert_eq!(store.contains(reg), (mask >> (15 - bit)) & 1 != 0);
    assert_eq!(load.contains(reg), (mask >> bit) & 1 != 0);
}
