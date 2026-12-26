//! WDC Table 5-5 and §§7.8.3, 7.10. REP and SEP independently
//! clear or set M and X in native mode. Emulation pins both bits.
use typed_isa_core::{FlowError, FlowGraph};
use w65c816::{AnalysisPoint, CodeLocation, CpuMode as M, W65C816M8X8, decode_bytes, semantics_at};

#[test]
fn the_two_paths_must_agree_on_the_widths_before_rti() {
    // Index the native states with the two status bits in P[5:4].
    let modes = [
        M::NATIVE_M16_X16,
        M::NATIVE_M16_X8,
        M::NATIVE_M8_X16,
        M::NATIVE_M8_X8,
        M::Emulation,
    ];
    let ops: Vec<_> = [0xc2, 0xe2]
        .into_iter()
        .flat_map(|op| [0u8, 0x10, 0x20, 0x30, 0xff].map(|mask| (op, mask)))
        .collect();
    let pc = |off| CodeLocation::new(0x81, off);
    for (j, mode) in modes.into_iter().enumerate() {
        let next = |(op, mask): (u8, u8)| {
            let bits = usize::from(mask >> 4) & 3;
            if j == 4 {
                4
            } else if op == 0xc2 {
                j & !bits
            } else {
                j | bits
            }
        };
        let ins = |op, n| decode_bytes(&[op, n], mode.widths()).unwrap().instruction;
        for &a in &ops {
            for &b in &ops {
                // BEQ other / change / BRA join / other: change / join: RTI
                let code = [
                    (pc(0), ins(0xf0, 4)),
                    (pc(2), ins(a.0, a.1)),
                    (pc(4), ins(0x80, 2)),
                    (pc(6), ins(b.0, b.1)),
                    (pc(8), ins(0x40, 0)),
                ];
                let graph = FlowGraph::<W65C816M8X8>::propagate_with(
                    &code,
                    AnalysisPoint::new(pc(0), mode),
                    |i, p| semantics_at(i, p.location(), p.mode().unwrap()),
                );
                if next(a) != next(b) {
                    assert!(matches!(graph, Err(FlowError::ConflictingEntry(4))));
                    continue;
                }
                let graph = graph.unwrap();
                let join = graph
                    .facts()
                    .instructions()
                    .iter()
                    .find(|p| p.point.location() == pc(8))
                    .unwrap();
                assert_eq!(join.point.mode(), Some(modes[next(a)]));
                assert!(matches!(
                    join.semantics.control_flow.action,
                    typed_isa_core::ControlAction::ExceptionReturn { .. }
                ));
            }
        }
    }
}
