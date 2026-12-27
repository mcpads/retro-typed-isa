//! Direct transfers into a gapped output, including the architectural
//! address check even when a caller supplied an in-range byte offset.
use super::Rows;
use typed_isa_core::{
    DirectControlKind, InstructionBytes, InstructionSpan, LocalControlFailure, LocalControlSite,
    ResolvedLabel, validate_local_control_target,
};

pub(super) fn compare(rows: &mut Rows) {
    for mask in 0..16 {
        let spans: Vec<_> = (0..4)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| InstructionSpan {
                offset: 2 * i,
                location: (0, 2 * i),
                instruction: (),
                bytes: InstructionBytes::new([0, 0]).unwrap(),
            })
            .collect();
        let labels = ["a", "b"].map(|name| ResolvedLabel {
            name: name.to_owned(),
            offset: 8,
            location: (0, 8),
        });
        for k in 0..10 {
            for bank in 0..2 {
                for mapped in [false, true] {
                    for named in [false, true] {
                        let args = [mask, k as u32, bank, u32::from(mapped), u32::from(named)];
                        let expected = rows.expected("local", &args);
                        for kind in [
                            DirectControlKind::Transfer,
                            DirectControlKind::LinkedTransfer,
                        ] {
                            let site = LocalControlSite {
                                offset: 0,
                                source: (0, 0),
                                target: (bank, k),
                                kind,
                            };
                            let names = if named { labels.as_slice() } else { &[] };
                            let result = validate_local_control_target::<_, _, ()>(
                                &spans,
                                names,
                                8,
                                mapped.then_some(k),
                                site,
                            );
                            let actual = match result {
                                Ok(None) => [0, 0],
                                Err(error) => {
                                    assert_eq!(error.site, site);
                                    assert_eq!(error.failure, LocalControlFailure::NotInstruction);
                                    if named && (bank, k) == (0, 8) {
                                        assert_eq!(error.labels, ["a", "b"]);
                                    } else {
                                        assert!(error.labels.is_empty());
                                    }
                                    [1, 0]
                                }
                                Ok(Some(i)) => [2, i as u32],
                            };
                            assert_eq!(expected, actual, "{args:?} {kind:?}");
                        }
                    }
                }
            }
        }
    }
}
