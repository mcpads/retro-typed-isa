//! Compare analysis and image contracts with the executable specifications.
mod call_aliases;
mod call_limits;
mod call_storage;
mod counted;
mod cursor;
mod image;
mod interfaces;
mod outputs;
mod registers;
mod routes;
#[path = "../rows.rs"]
mod rows;
mod store_profiles;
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
    rows.finish("contract");
}
