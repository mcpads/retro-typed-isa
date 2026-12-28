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
