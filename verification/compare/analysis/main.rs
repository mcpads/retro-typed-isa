//! Compare independently enumerated public API results with the Lean stream.
mod allegrex_paths;
mod alternatives;
mod arm_carry;
mod arm_guard;
mod arm_results;
mod call_certificates;
mod calls;
mod compare_flags;
mod conditions;
mod counted_branches;
mod dispatch_paths;
mod entry_checks;
mod flow;
mod graph_certificates;
mod guard_certificates;
mod guard_domains;
mod guarded_image;
mod guarded_pages;
mod guarded_paths;
mod guarded_repeat;
mod i386_guards;
mod i386_operands;
mod installation;
mod lanes;
mod mapped_transfers;
mod mips_operands;
mod nec_guards;
mod nested_frames;
mod operand_policy;
mod page_certificates;
mod page_image;
mod page_map;
mod page_transfers;
mod paths;
mod power_guards;
mod power_operands;
mod psx_delay;
mod repeat_graph;
mod repeats;
mod segment_image;
mod segment_strings;
mod segmented;
mod slot_paths;
mod stack_storage;
mod string_certificates;
mod string_flags;
mod string_paths;
mod thumb_evidence;
mod tlcs_guards;
mod tlcs_operands;
mod transfers;
mod v810_guards;
mod v810_operands;
mod wide_branches;

use program_analysis::MAX_ALTERNATIVES;

#[path = "../rows.rs"]
mod rows;
use rows::Rows;

fn main() {
    assert_eq!(std::env::args().len(), 1);
    assert_eq!(MAX_ALTERNATIVES, 256, "documented assignment limit");
    let mut rows = Rows::new();
    alternatives::compare(&mut rows);
    transfers::compare(&mut rows);
    lanes::compare(&mut rows);
    flow::compare(&mut rows);
    calls::compare(&mut rows);
    installation::compare(&mut rows);
    conditions::compare(&mut rows);
    arm_guard::compare(&mut rows);
    compare_flags::compare(&mut rows);
    paths::compare(&mut rows);
    repeats::compare(&mut rows);
    slot_paths::compare(&mut rows);
    arm_carry::compare(&mut rows);
    guarded_paths::compare(&mut rows);
    nested_frames::compare(&mut rows);
    repeat_graph::compare(&mut rows);
    mapped_transfers::compare(&mut rows);
    guarded_image::compare(&mut rows);
    stack_storage::compare(&mut rows);
    counted_branches::compare(&mut rows);
    entry_checks::compare(&mut rows);
    call_certificates::compare(&mut rows);
    graph_certificates::compare(&mut rows);
    guard_certificates::compare(&mut rows);
    arm_results::compare(&mut rows);
    thumb_evidence::compare(&mut rows);
    allegrex_paths::compare(&mut rows);
    psx_delay::compare(&mut rows);
    guarded_repeat::compare(&mut rows);
    segmented::compare(&mut rows);
    page_map::compare(&mut rows);
    page_image::compare(&mut rows);
    page_transfers::compare(&mut rows);
    page_certificates::compare(&mut rows);
    segment_strings::compare(&mut rows);
    string_paths::compare(&mut rows);
    string_flags::compare(&mut rows);
    dispatch_paths::compare(&mut rows);
    string_certificates::compare(&mut rows);
    guarded_pages::compare(&mut rows);
    v810_operands::compare(&mut rows);
    tlcs_operands::compare(&mut rows);
    mips_operands::compare(&mut rows);
    power_operands::compare(&mut rows);
    i386_operands::compare(&mut rows);
    segment_image::compare(&mut rows);
    power_guards::compare(&mut rows);
    wide_branches::compare(&mut rows);
    i386_guards::compare(&mut rows);
    nec_guards::compare(&mut rows);
    v810_guards::compare(&mut rows);
    tlcs_guards::compare(&mut rows);
    guard_domains::compare(&mut rows);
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
