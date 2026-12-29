//! Compare public assembly decisions with independent placement models.
mod branch_layout;
mod coordinates;
mod exchange;
mod layout;
mod local;
mod profiles;
#[path = "../rows.rs"]
mod rows;
mod settlement;
mod slots;
use rows::Rows;

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    local::compare(&mut rows);
    profiles::compare(&mut rows);
    coordinates::compare(&mut rows);
    settlement::compare(&mut rows);
    slots::compare(&mut rows);
    exchange::compare(&mut rows);
    branch_layout::compare(&mut rows);
    rows.finish("assembly");
}
