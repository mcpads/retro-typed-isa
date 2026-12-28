//! Compare analysis and image contracts with the executable specifications.
mod counted;
mod cursor;
mod image;
mod interfaces;
mod outputs;
mod registers;
mod routes;
#[path = "../rows.rs"]
mod rows;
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
    rows.finish("contract");
}
