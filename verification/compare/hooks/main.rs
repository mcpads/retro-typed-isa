//! Check supplied patch inventories, hook plans and exact emitted programs.
mod edges;
mod inline;
mod installation;
mod policy;
mod route;
#[path = "../rows.rs"]
mod rows;
mod widths;
use rows::Rows;

fn main() {
    assert_eq!(std::env::args().len(), 1);
    let mut rows = Rows::new();
    inline::compare(&mut rows);
    policy::compare(&mut rows);
    route::compare(&mut rows);
    edges::compare(&mut rows);
    installation::compare(&mut rows);
    widths::compare(&mut rows);
    rows.finish("hooks");
}
