//! Redirect a synthetic site across jump regions, preserving the original RA.
//! The two image ranges have unrelated file offsets and CPU addresses.
use checked_trampoline::{Hook, HookWrites, LinkMode, Options};
use expected_write::{ImageRegion, RegionKind, WritePlan};
use psx_r3000a::{Instruction, Location::Gpr, PsxR3000A, Register as R};

const SITE: u32 = 0x8001_2000;
const BODY: u32 = 0xa003_8400;
const SOURCE: [u8; 24] = [
    7, 0, 9, 0x24, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

fn image_offset(pc: &u32) -> Option<usize> {
    match *pc {
        a if (SITE..SITE + 24).contains(&a) => Some(8 + (a - SITE) as usize),
        a if (BODY..BODY + 48).contains(&a) => Some(80 + (a - BODY) as usize),
        _ => None,
    }
}

fn prepare(
    map: impl Fn(&u32) -> Option<usize>,
) -> Result<HookWrites<'static, PsxR3000A>, checked_trampoline::Error> {
    // The new payload may change T1 because replay assigns T1 before use.
    let site = Hook::<PsxR3000A> {
        entry: SITE,
        trampoline: BODY,
        original: &SOURCE,
        free: &[0xff; 48],
        payload: &[Instruction::Ori {
            rt: R::T1,
            rs: R::ZERO,
            immediate: 3,
        }],
        outputs: &[Gpr(R::AT), Gpr(R::T0)],
        entries: &[],
        retained: &[],
        stack_budget: 0,
    };
    let options = Options {
        link: LinkMode::SaveIn(&Gpr(R::T0)),
        target_register: Some(&Gpr(R::AT)),
        preserve: &[Gpr(R::RA)],
        ..Options::default()
    };
    site.prepare_writes(&options, |p| p & 0x1fff_ffff, |_| None, map, "width")
}

fn layout() -> WritePlan {
    let code = |id: &str, range| ImageRegion {
        id: id.into(),
        range,
        kind: RegionKind::MachineCode,
        reason: "synthetic code area".into(),
    };
    WritePlan::new()
        .region(code("text", 8..32))
        .region(code("free", 80..128))
}
fn fixture() -> Vec<u8> {
    let mut image = vec![0xff; 128];
    image[8..32].copy_from_slice(&SOURCE);
    image
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let image = fixture();
    let pair = prepare(image_offset)?;
    let output = pair.apply(&image, layout())?;
    pair.audit(&image, &output, layout())?;
    let plan = pair.plan();
    println!(
        "Site {:02x?}, body {:02x?}, resume {:#010x}",
        plan.site.bytes(),
        plan.body.bytes(),
        plan.resume
    );
    Ok(())
}

#[test]
fn call_and_body_are_both_bound_to_the_original_and_the_mapped_layout() {
    let pair = prepare(image_offset).unwrap();
    let image = fixture();
    let output = pair.apply(&image, layout()).unwrap();
    assert_eq!(&output[8..32], pair.plan().site.bytes());
    assert_eq!(&output[80..116], pair.plan().body.bytes());
    assert_eq!(&output[32..80], &image[32..80]);
    assert_eq!(pair.plan().resume, SITE + 24);
    for offset in [8, 31, 80, 115] {
        let mut changed = image.clone();
        changed[offset] ^= 1;
        assert!(pair.apply(&changed, layout()).is_err());
    }
    for offset in [0, 9, 81, 127] {
        let mut changed = output.clone();
        changed[offset] ^= 1;
        assert!(pair.audit(&image, &changed, layout()).is_err());
    }
    let mut protected = layout();
    protected.regions[1].kind = RegionKind::Protected;
    assert!(pair.apply(&image, protected).is_err());
    let mut moved = pair.add_to(layout());
    moved.writes[1].offset += 4;
    assert!(moved.apply(&image, Some(&pair)).is_err());
    let mut swapped = pair.add_to(layout());
    swapped.writes[0].intent = swapped.writes[1].intent.clone();
    assert!(swapped.apply(&image, Some(&pair)).is_err());
    let mut forged = pair.add_to(layout());
    forged.writes[0].replacement[0] ^= 1;
    assert!(forged.apply(&image, Some(&pair)).is_err());
}
#[test]
fn an_incomplete_or_discontinuous_code_mapping_cannot_be_applied() {
    for replacement in [None, Some(104), Some(usize::MAX)] {
        assert!(
            prepare(|p| if *p == BODY + 12 {
                replacement
            } else {
                image_offset(p)
            })
            .is_err()
        );
    }
}
