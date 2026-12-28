//! Long-running products kept separate from the routine comparison.
#[path = "../pair.rs"]
mod pair;
use pair::check;

#[path = "../nec_address.rs"]
mod nec_address;
mod wdc;

#[test]
fn nec_all_modrm_words() {
    nec_address::addresses(true);
}

#[path = "../v810_words.rs"]
mod v810_words;

#[test]
fn v810_all_second_halfwords() {
    let mut admitted = 0u32;
    for first in 0xa000..=u16::MAX {
        for second in 0..=u16::MAX {
            admitted += u32::from(v810_words::verify(first, second));
        }
    }
    // Six immediate and thirteen transfer forms, two signed even
    // jumps and eight extended operations with zero RFU fields.
    assert_eq!(admitted, 19 * 1024 * 65536 + 2 * 1024 * 32768 + 8 * 1024);
}

#[path = "../tlcs_addresses.rs"]
mod tlcs_addresses;

#[test]
fn tlcs_all_direct24_and_register_displacements() {
    tlcs_addresses::memory(true);
}
