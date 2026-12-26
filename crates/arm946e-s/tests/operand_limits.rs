// ARM DDI 0100I, addressing modes A5.1 (register shift), A5.2, A5.3,
// A4 LDM/STM and A4.1.26/45/102 (LDRD, PLD, STRD). Both cores predate v6.
use arm946e_s::{decode_arm_bytes, encode_arm_bytes};

fn both(word: u32, allowed: bool) {
    let bytes = word.to_le_bytes();
    let v4 = arm7tdmi::decode_arm_bytes(&bytes);
    let v5 = decode_arm_bytes(&bytes);
    assert_eq!((v4.is_ok(), v5.is_ok()), (allowed, allowed), "{word:08x}");
    if allowed {
        assert_eq!(arm7tdmi::encode_arm_bytes(&v4.unwrap()).unwrap(), bytes);
        assert_eq!(encode_arm_bytes(&v5.unwrap()).unwrap(), bytes);
    }
}

#[test]
fn register_shifts_exclude_pc_from_all_four_selectors() {
    for shift in 0..4 {
        for slot in [0, 8, 12, 16] {
            both(0xe080_0010 | shift << 5 | 15 << slot, false);
        }
        both(0xe081_2314 | shift << 5, true);
    }
    both(0xe08f_0001, true); // ADD r0, pc, r1 (immediate shift)
}

#[test]
fn transfers_with_writeback_keep_the_base_distinct() {
    for w in [
        0xe481_1004,
        0xe5e1_1004,
        0xe0c1_10b2,
        0xe6b1_0001,
        0xe1b1_00b1,
    ] {
        both(w, false);
    }
    for w in [
        0xe581_1004,
        0xe5c1_1004,
        0xe1c1_10b2,
        0xe791_0001,
        0xe191_00b1,
    ] {
        both(w, true);
    }
}

#[test]
fn offset_is_not_a_pc_relative_base() {
    for w in [
        0xe791_000f,
        0xe791_01ef,
        0xe191_00bf,
        0xe5c1_f000,
        0xe4b1_f004,
    ] {
        both(w, false);
    }
    for w in [
        0xe79f_0001,
        0xe19f_00b1,
        0xe581_f000,
        0xe491_f004,
        0xe4a1_f004,
    ] {
        both(w, true);
    }
}

#[test]
fn user_bank_transfer_cannot_write_back_but_exception_return_can() {
    both(0xe8ed_0001, false);
    both(0xe8fd_0001, false);
    both(0xe8cd_0001, true);
    both(0xe8dd_0001, true);
    both(0xe8fd_8001, true);
}

#[test]
fn doubleword_transfers_protect_both_registers_and_preload_checks_its_index() {
    for w in [
        0xe184_00d0u32,
        0xe184_00d1,
        0xe184_00df,
        0xe184_00ff,
        0xe1a1_00f3,
        0xe1a0_00f3,
        0xe1a4_00d4,
        0xf7d0_f00f,
    ] {
        assert!(decode_arm_bytes(&w.to_le_bytes()).is_err(), "{w:08x}");
    }
    for w in [0xe184_00f1u32, 0xe1a4_00d3, 0xf7df_f000] {
        let bytes = w.to_le_bytes();
        assert_eq!(
            encode_arm_bytes(&decode_arm_bytes(&bytes).unwrap()).unwrap(),
            bytes
        );
    }
}
