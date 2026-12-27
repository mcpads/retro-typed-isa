//! Compare independently enumerated public API results with the Lean stream.
mod alternatives;
mod calls;
mod flow;
mod installation;
mod lanes;
mod transfers;

use program_analysis::MAX_ALTERNATIVES;

#[path = "../rows.rs"]
mod rows;
use rows::Rows;

fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--budget"] {
        println!("{MAX_ALTERNATIVES}");
        return;
    }
    assert!(args.is_empty(), "unexpected arguments");
    let mut rows = Rows::new();
    alternatives::compare(&mut rows);
    transfers::compare(&mut rows);
    lanes::compare(&mut rows);
    flow::compare(&mut rows);
    calls::compare(&mut rows);
    installation::compare(&mut rows);
    rows.finish("analysis");
}

fn span_fields(
    span: Result<program_analysis::ByteSpan, program_analysis::alignment::Error>,
) -> Vec<u32> {
    use program_analysis::alignment::Error;
    match span {
        Ok(b) => vec![0, b.first(), b.last()],
        Err(Error::Overflow) => vec![1],
        Err(Error::Misaligned { address, alignment }) => vec![2, address, alignment],
        Err(Error::Unresolved) => vec![3],
        Err(e) => panic!("unexpected address error {e}"),
    }
}
