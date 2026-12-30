//! These inputs start after the dispatch slot. Exercise the shared
//! obligations independently of how a prefix computes its route states.
use super::*;
use crate::{RegisterValue::Constant, memory::StorageWindow};
use psx_r3000a::{
    Instruction, Location, Location::Gpr, PsxR3000A as Cpu, Register as R, decode_word,
};

const ROOT: u32 = 0x100;
const JR: u32 = 0x03e0_0008;
const FLAT: &[StorageWindow] = &[StorageWindow {
    logical: ByteSpan::ALL,
    offset: 0,
    space: 0,
}];

fn code<const N: usize>(entry: u32, words: [u32; N]) -> [(u32, Instruction); N] {
    std::array::from_fn(|i| {
        let site = entry + i as u32 * 4;
        (site, decode_word(words[i], site).unwrap())
    })
}

fn common() -> ArmContract<'static, Location> {
    ArmContract {
        alignment: 8,
        stack_limit: 24,
        placement: StackPlacement {
            sp: 0x4000,
            allocation: ByteSpan::ALL,
            windows: FLAT,
            protected: &[],
        },
        preserves: &[],
        returns: &[],
        memory: Policy::default(),
    }
}

#[test]
fn repeated_destinations_do_not_coalesce_distinct_inputs() {
    let a0 = Gpr(R::A0);
    let body = code(ROOT, [JR, 0x2402_0007]); // ADDIU v0,zero,7 in the return slot
    let arm = Arm {
        entry: ROOT,
        code: &body,
        contract: Contract {
            requires: &[(a0, 2..=3)],
            preserves: &[Gpr(R::S0)],
            returns: &[(Gpr(R::V0), Constant(7))],
            ..Default::default()
        },
    };
    let group = ArmContract {
        preserves: &[Gpr(R::S0)],
        returns: &[(Gpr(R::V0), 7)],
        ..common()
    };
    let rows = |last| [(ROOT, vec![(a0, 2)]), (ROOT, last)];
    let verified = close::<Cpu>(&[arm], &group, &rows(vec![(a0, 3)]), &[]).unwrap();
    assert_eq!(verified.roots(), &[ROOT]);
    assert_eq!(verified.peak(), 0);
    for last in [vec![], vec![(a0, 4)], vec![(a0, 2), (a0, 3)]] {
        assert!(matches!(close::<Cpu>(&[arm], &group, &rows(last), &[]),
            Err(ArmError::Argument { entry: ROOT, route: 1, location }) if location == a0));
    }
    let rows = rows(vec![(a0, 3)]);
    // The body still sets v0 and leaves s0 alone. Neither fact may be
    // imported through the interface if the declaration omits it.
    let mut missing = arm;
    missing.contract.returns = &[];
    assert!(matches!(
        close::<Cpu>(&[missing], &group, &rows, &[]),
        Err(ArmError::Return { .. })
    ));
    missing = arm;
    missing.contract.preserves = &[];
    assert!(matches!(
        close::<Cpu>(&[missing], &group, &rows, &[]),
        Err(ArmError::Preserve { .. })
    ));
    let wrong = ArmContract {
        returns: &[(Gpr(R::V0), 8)],
        ..group
    };
    assert!(matches!(
        close::<Cpu>(&[arm], &wrong, &rows, &[]),
        Err(ArmError::Return { .. })
    ));
    let absent = ArmContract {
        preserves: &[Gpr(R::S1)],
        ..group
    };
    assert!(matches!(
        close::<Cpu>(&[arm], &absent, &rows, &[]),
        Err(ArmError::Preserve { .. })
    ));
    let overlap = ArmContract {
        preserves: &[Gpr(R::V0)],
        ..group
    };
    assert!(matches!(
        close::<Cpu>(&[arm], &overlap, &rows, &[]),
        Err(ArmError::Invalid(_))
    ));
}

#[test]
fn a_callee_may_use_arguments_only_when_not_itself_a_root() {
    let main = code(
        ROOT,
        [
            0x27bd_fff0,
            0xafbf_000c, // reserve 16 bytes and save ra
            0x0c00_0080,
            0, // JAL 200h / NOP
            0x8fbf_000c,
            0x27bd_0010,
            JR,
            0,
        ],
    );
    let child = code(
        0x200,
        [
            0xafa0_0004, // SW zero,4(sp) in the incoming argument area
            0x27bd_fff8,
            JR,
            0x27bd_0008, // reserve 8 more, then release in the slot
        ],
    );
    let arms = [
        Arm {
            entry: ROOT,
            code: &main,
            contract: Contract::default(),
        },
        Arm {
            entry: 0x200,
            code: &child,
            contract: Contract {
                stack_arguments: 8,
                ..Default::default()
            },
        },
    ];
    let rows = [(ROOT, vec![])];
    let verified = close::<Cpu>(&arms, &common(), &rows, &[]).unwrap();
    assert_eq!(verified.peak(), 24);
    assert_eq!(verified.proof().calls(ROOT).unwrap()[0].depth, 16);
    let small = ArmContract {
        stack_limit: 23,
        ..common()
    };
    assert!(matches!(
        close::<Cpu>(&arms, &small, &rows, &[]),
        Err(ArmError::Storage(_))
    ));
    let both = [(ROOT, vec![]), (0x200, vec![])];
    assert!(matches!(
        close::<Cpu>(&arms, &common(), &both, &[]),
        Err(ArmError::Stack(0x200))
    ));
    let reserved = ByteSpan::new(0x4000 - 24, 1).unwrap();
    assert!(matches!(
        close::<Cpu>(&arms, &common(), &rows, &[reserved]),
        Err(ArmError::Storage(_))
    ));
    assert!(matches!(
        close::<Cpu>(&arms[..1], &common(), &rows, &[]),
        Err(ArmError::Calls(_))
    ));
    let read = code(0x200, [0x8c08_0600, 0, JR, 0]); // LW t0,600h(zero) / NOP
    let child = Arm {
        code: &read,
        ..arms[1]
    };
    assert!(matches!(
        close::<Cpu>(&[arms[0], child], &common(), &rows, &[]),
        Err(ArmError::Read {
            entry: 0x200,
            site: 0x200
        })
    ));

    let save = code(ROOT, [0xafb0_0000, JR, 0]); // SW s0,0(sp)
    let output = Arm {
        entry: ROOT,
        code: &save,
        contract: Contract {
            saves: &[(0, Gpr(R::S0))],
            ..Default::default()
        },
    };
    assert!(matches!(
        close::<Cpu>(&[output], &common(), &rows, &[]),
        Err(ArmError::Stack(ROOT))
    ));
}

#[test]
fn every_definition_must_be_used_and_non_stack_reads_are_not_authorized() {
    let main = code(ROOT, [JR, 0]);
    let other = code(0x200, [JR, 0]);
    let arms = [
        Arm {
            entry: ROOT,
            code: &main,
            contract: Contract::default(),
        },
        Arm {
            entry: 0x200,
            code: &other,
            contract: Contract::default(),
        },
    ];
    let rows = [(ROOT, vec![])];
    assert!(matches!(
        close::<Cpu>(&arms, &common(), &rows, &[]),
        Err(ArmError::Unused(0x200))
    ));
    assert!(matches!(
        close::<Cpu>(&arms[1..], &common(), &rows, &[]),
        Err(ArmError::Missing(ROOT))
    ));
    assert!(matches!(
        close::<Cpu>(&arms, &common(), &[], &[]),
        Err(ArmError::NoRoutes)
    ));
    let load = code(ROOT, [0x8c08_0600, 0, JR, 0]); // LW t0,600h(zero) / NOP
    let body = Arm {
        code: &load,
        ..arms[0]
    };
    let mut group = common();
    group.memory.readable = &[ByteSpan::ALL];
    assert!(matches!(
        close::<Cpu>(&[body], &group, &rows, &[]),
        Err(ArmError::Read {
            entry: ROOT,
            site: ROOT
        })
    ));
}

#[test]
fn a_permitted_store_must_still_avoid_the_prefix_and_all_protection() {
    let body = code(ROOT, [JR, 0xac00_0600]); // SW zero,600h(zero)
    let arms = [Arm {
        entry: ROOT,
        code: &body,
        contract: Contract::default(),
    }];
    let rows = [(ROOT, vec![])];
    let store = ByteSpan::new(0x600, 4).unwrap();
    // CPU 800h maps to the last physical byte of the store.
    let windows = [
        StorageWindow {
            logical: ByteSpan::new(0, 0x800).unwrap(),
            space: 0,
            offset: 0,
        },
        StorageWindow {
            logical: ByteSpan::new(0x800, 4).unwrap(),
            space: 0,
            offset: 0x603,
        },
    ];
    let mut group = common();
    group.placement.windows = &windows;
    assert!(matches!(
        close::<Cpu>(&arms, &group, &rows, &[]),
        Err(ArmError::Write { site: 0x104, .. })
    ));
    let allowed = [store];
    group.memory.writable = &allowed;
    close::<Cpu>(&arms, &group, &rows, &[]).unwrap();
    let blocked = [windows[1].logical];
    let check = |g: &ArmContract<'_, Location>, extra: &[ByteSpan]| {
        assert!(matches!(
            close::<Cpu>(&arms, g, &rows, extra),
            Err(ArmError::Storage(AliasError::Alias {
                site: 0x104,
                address: 0x603,
                other: 0x800,
                ..
            }))
        ));
    };
    check(&group, &blocked);
    group.memory.protected = &blocked;
    check(&group, &[]);
    group.memory.protected = &[];
    group.placement.protected = &blocked;
    check(&group, &[]);
}
