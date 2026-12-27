//! Local direct control, reference/assembly.md. Enumerate membership instead
//! of relying on the search positions or on flattened CPU addresses.
use super::*;
use crate::InstructionBytes;

type Address = (u16, u32);

fn span(offset: usize) -> InstructionSpan<Address, ()> {
    InstructionSpan {
        offset,
        location: kani::any(),
        bytes: InstructionBytes::new([0]).unwrap(),
        instruction: (),
    }
}

fn edge() -> LocalControlSite<Address> {
    LocalControlSite {
        offset: kani::any(),
        source: kani::any(),
        target: kani::any(),
        kind: if kani::any() {
            DirectControlKind::Transfer
        } else {
            DirectControlKind::LinkedTransfer
        },
    }
}

#[kani::proof]
#[kani::unwind(7)]
fn local_membership() {
    let len: usize = kani::any();
    let [a, b, c, d]: [usize; 4] = kani::any();
    let count: usize = kani::any();
    kani::assume(count <= 4);
    let all = [span(a), span(b), span(c), span(d)];
    let spans = &all[..count];
    let site = edge();
    let offset: usize = kani::any();
    let mut found = None;
    for (i, s) in spans.iter().enumerate() {
        kani::assume(s.offset < len);
        if i > 0 {
            kani::assume(spans[i - 1].offset < s.offset);
        }
        if (s.offset, s.location) == (offset, site.target) {
            found = Some(i);
        }
    }
    let result = validate_local_control_target::<_, _, ()>(spans, &[], len, Some(offset), site);
    if let Some(i) = found {
        assert_eq!(result.unwrap(), Some(i));
    } else if offset >= len {
        assert_eq!(result.unwrap(), None);
    } else {
        let error = result.unwrap_err();
        assert_eq!(error.site, site);
        assert_eq!(error.failure, LocalControlFailure::NotInstruction);
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn defined_end() {
    let len = kani::any();
    let site = edge();
    let offset: Option<usize> = kani::any();
    let labels = [ResolvedLabel {
        name: String::new(),
        offset: len,
        location: kani::any(),
    }];
    let result = validate_local_control_target::<_, (), ()>(&[], &labels, len, offset, site);
    let defined = labels[0].location == site.target;
    if defined || offset.is_some_and(|o| o < len) {
        let e = result.unwrap_err();
        assert_eq!(e.site, site);
        assert_eq!(e.labels.len(), usize::from(defined));
        assert_eq!(e.failure, LocalControlFailure::NotInstruction);
    } else {
        assert_eq!(result.unwrap(), None);
    }
}
