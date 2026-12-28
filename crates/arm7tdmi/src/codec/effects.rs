//! ARM DDI 0100I A4 LDM/STM, A5.4. Check the admitted ARM7 subset,
//! including the profile's rejection of unknown writeback values.
use super::*;

#[kani::proof]
fn arm_block_fields() {
    let body = kani::any::<u32>() & 0x01ff_ffff;
    let word = 0xe800_0000 | body;
    let mask = word as u16;
    let rn = ((word >> 16) & 15) as u8;
    let load = word & (1 << 20) != 0;
    let update = word & (1 << 21) != 0;
    let s = word & (1 << 22) != 0;
    let exception = load && mask >= 0x8000;
    let banked = s && !exception;
    let includes_base = mask & (1 << rn) != 0;
    let lower = mask % (1 << rn) != 0;
    let allowed =
        mask != 0 && rn != 15 && !(update && (banked || (includes_base && (load || lower))));
    let result = decode_block_transfer(word, Condition::Always);
    assert_eq!(result.is_ok(), allowed);
    if let Ok(op) = result {
        let ArmInstruction::BlockTransfer {
            registers,
            base,
            addressing,
            load: ld,
            user_registers,
            write_back,
            ..
        } = op
        else {
            panic!("block instruction")
        };
        assert_eq!(registers.bits(), mask);
        assert_eq!(base.index(), rn);
        assert_eq!((ld, user_registers, write_back), (load, s, update));
        assert_eq!(
            addressing.fields(),
            (word & (1 << 24) != 0, word & (1 << 23) != 0)
        );
    }
}
