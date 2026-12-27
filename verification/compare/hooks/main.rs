//! Check supplied patch inventories, hook plans and exact emitted programs.
mod edges;
mod inline;
mod policy;
mod route;
#[path = "../rows.rs"]
mod rows;
use rows::Rows;

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    inline::compare(&mut rows);
    policy::compare(&mut rows);
    route::compare(&mut rows);
    edges::compare(&mut rows);
    rows.finish("hooks");
}
