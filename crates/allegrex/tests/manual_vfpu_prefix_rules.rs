use std::collections::BTreeMap;

use allegrex::VfpuForm;

#[path = "fixtures/vfpu_prefix.rs"]
mod rules;
use rules::MANUAL_PREFIX_RULE_GROUPS;

#[test]
fn every_manual_vfpu_form_has_its_source_prefix_rules() {
    let mut expected = BTreeMap::new();
    for (rules, mnemonics) in MANUAL_PREFIX_RULE_GROUPS {
        for mnemonic in *mnemonics {
            assert!(expected.insert(*mnemonic, *rules).is_none(), "{mnemonic}");
        }
    }
    assert_eq!(expected.len(), 268);

    let actual: BTreeMap<_, _> = VfpuForm::all()
        .map(|form| (form.mnemonic(), form.prefix_rules()))
        .collect();
    assert_eq!(actual, expected);
}
