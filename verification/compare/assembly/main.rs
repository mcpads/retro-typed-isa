//! Compare public assembly decisions with independent placement models.
mod coordinates;
mod layout;
mod local;
mod profiles;
#[path = "../rows.rs"]
mod rows;
use rows::Rows;

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    local::compare(&mut rows);
    profiles::compare(&mut rows);
    coordinates::compare(&mut rows);
    rows.finish("assembly");
}
