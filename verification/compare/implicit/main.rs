//! Observe public decoder facts for roles named by the manual traces.
//! None of the projection functions know which direction or guard to expect.
mod arm;
mod cache;
mod intel;
mod legacy;
mod mips;
mod motorola;
mod nec;
mod power;
#[path = "../rows.rs"]
mod rows;
mod small;
mod toshiba;
mod vseries;

use rows::Rows;
use typed_isa_core::{AccessKind, AccessOccurrence, LocationAccess};

fn project<L>(accesses: &[LocationAccess<L>], role: impl Fn(&L) -> Option<u32>) -> Vec<u32> {
    project_roles(accesses, role)
}

// A whole status word and its individual fields denote the same uses.
// Expand the profile's live fields before comparing directions and guards.
fn status_roles(role: Option<u32>, whole: u32, count: u32) -> std::ops::Range<u32> {
    match role {
        Some(n) if n == whole => 0..count,
        Some(n) => n..n + 1,
        None => 0..0,
    }
}

fn project_roles<L, R: IntoIterator<Item = u32>>(
    accesses: &[LocationAccess<L>],
    roles: impl Fn(&L) -> R,
) -> Vec<u32> {
    let mut facts = Vec::new();
    for a in accesses {
        for role in roles(&a.location) {
            let event = 2 * role + u32::from(a.kind == AccessKind::Write);
            facts.push(2 * event + u32::from(a.occurrence == AccessOccurrence::Conditional));
        }
    }
    facts.sort_unstable();
    facts.dedup();
    facts
}

type Suite = (&'static str, fn(&mut Rows));

fn main() -> Result<(), &'static str> {
    let groups: &[Suite] = &[
        ("w65c816", small::w65c816),
        ("rp2a03", small::rp2a03),
        ("huc6280", small::huc6280),
        ("sm83", small::sm83),
        ("arm", arm::compare),
        ("v810", nec::compare),
        ("sh4", cache::compare),
        ("mips", mips::compare),
        ("powerpc", power::compare),
        ("m68000", motorola::compare),
        ("tlcs900h", toshiba::compare),
        ("x86", |rows| {
            intel::compare(rows);
            vseries::compare(rows);
        }),
        ("z80", legacy::zilog),
        ("sh2", legacy::hitachi),
        ("psx", legacy::playstation),
    ];
    let mut args = std::env::args().skip(1);
    let group = args.next();
    if args.next().is_some() {
        return Err("expected at most one group");
    }
    let mut rows = Rows::new();
    if let Some(selected) = group {
        let (_, run) = groups
            .iter()
            .find(|(name, _)| *name == selected)
            .ok_or("unknown implicit access group")?;
        run(&mut rows);
    } else {
        for &(_, run) in groups {
            run(&mut rows);
        }
    }
    rows.finish("implicit");
    Ok(())
}
