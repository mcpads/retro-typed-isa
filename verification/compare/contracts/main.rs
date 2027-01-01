//! Compare analysis and image contracts with the executable specifications.
mod call_aliases;
mod call_arguments;
mod call_limits;
mod call_regions;
mod call_storage;
mod counted;
mod cursor;
mod frame_words;
mod image;
mod immediate_moves;
mod installation;
mod interfaces;
mod known_bits;
mod leaf_access;
mod m68k_dispatch;
mod outputs;
mod psx_call_paths;
mod registers;
mod routes;
#[path = "../rows.rs"]
mod rows;
mod store_profiles;
mod superh_dispatch;
mod wide_calls;
mod word_writes;
use rows::Rows;

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    registers::compare(&mut rows);
    outputs::compare(&mut rows);
    interfaces::compare(&mut rows);
    routes::compare(&mut rows);
    image::compare(&mut rows);
    cursor::compare(&mut rows);
    counted::compare(&mut rows);
    call_limits::compare(&mut rows);
    word_writes::compare(&mut rows);
    call_storage::compare(&mut rows);
    call_aliases::compare(&mut rows);
    store_profiles::compare(&mut rows);
    frame_words::compare(&mut rows);
    call_arguments::compare(&mut rows);
    call_regions::compare(&mut rows);
    known_bits::compare(&mut rows);
    immediate_moves::compare(&mut rows);
    leaf_access::compare(&mut rows);
    m68k_dispatch::compare(&mut rows);
    psx_call_paths::compare(&mut rows);
    superh_dispatch::compare(&mut rows);
    wide_calls::compare(&mut rows);
    installation::compare(&mut rows);
    rows.finish("contract");
}
