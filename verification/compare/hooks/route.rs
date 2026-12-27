//! Exact site and body bytes, including the call, both slots, restoration,
//! continuation, padding and every displaced instruction in order.
use super::Rows;
use checked_trampoline::{CallProfile, Error, Hook, LinkMode, Options};
use psx_r3000a as p;
use sh2 as h;
use std::hash::Hash;
use typed_isa_core::LocatedPoint;
use v30 as v;
use w65c816 as w;

const FREE: &[u8] = &[0xa5; 96];

fn observe<S: CallProfile>(
    mut hook: Hook<'_, S>,
    opts: &Options<'_, S>,
    addr: impl Fn(&S::CodeLocation) -> u32 + Copy,
) -> Vec<u32>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    let plan = match hook.check_with(opts, addr, |_| None) {
        Ok(p) => p,
        Err(Error::Link | Error::Capacity) => return vec![0],
        Err(e) => panic!("{e:?}"),
    };
    let site = S::program_bytes(&plan.site);
    let body = S::program_bytes(&plan.body);
    assert_eq!(plan.original, hook.original);
    assert_eq!(site.len(), hook.original.len());
    assert_eq!(plan.displaced_free, &hook.free[..body.len()]);
    assert!(plan.accesses.is_empty());
    let mut offset = 0;
    for span in &plan.displaced {
        let bytes = span.bytes.as_slice();
        assert_eq!(span.offset, offset);
        assert_eq!(
            span.location,
            S::advance(&hook.entry, offset).unwrap().code_location()
        );
        assert_eq!(bytes, &hook.original[offset..offset + bytes.len()]);
        offset += bytes.len();
    }
    assert_eq!(offset, site.len());
    assert_eq!(plan.resume, S::advance(&hook.entry, offset).unwrap());
    let mut result = vec![
        1,
        plan.continuation as u32,
        addr(&plan.resume.code_location()),
        plan.stack_peak as u32,
        plan.displaced.len() as u32,
        site.len() as u32,
    ];
    result.extend(site.iter().copied().map(u32::from));
    result.push(body.len() as u32);
    result.extend(body.iter().copied().map(u32::from));
    // Verify the required free space at its exact boundary.
    hook.free = &FREE[..body.len()];
    assert!(hook.check_with(opts, addr, |_| None).is_ok());
    hook.free = &FREE[..body.len() - 1];
    assert!(matches!(
        hook.check_with(opts, addr, |_| None),
        Err(Error::Capacity)
    ));
    result
}

fn v30(rows: &mut Rows) {
    use v::{Instruction::*, Operand::*, Register16 as R};
    let at = |off| {
        v::AnalysisPoint::new(
            v::CodeLocation { seg: 0x1000, off },
            v::InterruptState::Enabled,
        )
    };
    for pc in [0, 0x100, 0xfff0] {
        for n in 1..=4 {
            let original: Vec<_> = (1..=n).flat_map(|i| [0xb8, i, 0x12]).collect();
            let put = |r| Mov {
                dest: Reg16(r),
                src: Imm16(0x21),
            };
            for (k, payload) in [
                vec![],
                vec![put(R::AX)],
                vec![
                    Push { src: Reg16(R::BX) },
                    put(R::BX),
                    Pop { dest: Reg16(R::BX) },
                ],
            ]
            .into_iter()
            .enumerate()
            {
                let hook = Hook::<v::V30> {
                    entry: at(pc),
                    trampoline: at(0x200),
                    original: &original,
                    free: FREE,
                    payload: &payload,
                    outputs: &[],
                    stack_budget: 4,
                    entries: &[],
                    retained: &[],
                };
                rows.check(
                    "v30-plan",
                    &[pc.into(), n.into(), k as u32],
                    observe(hook, &Options::default(), |a| u32::from(a.off)),
                );
            }
        }
    }
}

fn native<S>(rows: &mut Rows, mode: u32)
where
    S: CallProfile<AnalysisPoint = w::AnalysisPoint, CodeLocation = w::CodeLocation>
        + w::W65C816Profile,
{
    let at = |bank, pc| {
        w::AnalysisPoint::new(
            w::CodeLocation::new(bank, pc),
            w::CpuMode::Native(S::WIDTHS),
        )
    };
    let push_pop = [w::Mnemonic::Phx, w::Mnemonic::Plx]
        .map(|op| w::Instruction::new(op, w::AddressingMode::Implied, w::Operand::None));
    for k in 0..4 {
        let mut original = if mode >= 2 {
            vec![0xa9, 0x11]
        } else {
            vec![0xa9, 0x11, 0x22]
        };
        original.extend([0xe8, 0x88]);
        original.extend(std::iter::repeat_n(0xea, k));
        for saved in [false, true] {
            let hook = Hook::<S> {
                entry: at(0x80, 0x8000),
                trampoline: at(0x81, 0x8100),
                original: &original,
                free: FREE,
                payload: if saved { &push_pop } else { &[] },
                outputs: &[],
                stack_budget: 5,
                entries: &[],
                retained: &[],
            };
            rows.check(
                "native-plan",
                &[mode, k as u32, saved.into()],
                observe(hook, &Options::default(), |a| a.to_u32()),
            );
        }
    }
}

fn sh(n: u32, route: u32, work: bool, allowed: bool) -> Vec<u32> {
    let original: Vec<_> = (1..=n).flat_map(|i| [0xe1, i as u8]).collect();
    let scratch = h::Location::Register(h::Register::R2);
    let opts = Options {
        link: match route {
            0 => LinkMode::Default,
            1 => LinkMode::Clobber,
            _ => LinkMode::SaveIn(&scratch),
        },
        ..Options::default()
    };
    let payload = [h::Instruction::MovImm {
        rn: h::Register::R1,
        imm: 0x55,
    }];
    let outputs = [if route == 2 { scratch } else { h::Location::Pr }];
    let hook = Hook::<h::Sh2> {
        entry: 0x1000,
        trampoline: 0x1100,
        original: &original,
        free: FREE,
        payload: if work { &payload } else { &[] },
        outputs: if allowed { &outputs } else { &[] },
        stack_budget: 0,
        entries: &[],
        retained: &[],
    };
    observe(hook, &opts, |a| *a)
}

fn psx(n: u32, route: u32, work: bool, allowed: bool) -> Vec<u32> {
    use p::{Location::Gpr, Register as R};
    let original: Vec<_> = (1..=n)
        .flat_map(|i| (0x2408_0000 + i).to_le_bytes())
        .collect();
    let scratch = Gpr(R::T1);
    let target = Gpr(R::T2);
    let via = route >= 3;
    let saved = matches!(route, 2 | 4);
    let opts = Options {
        link: match route {
            0 => LinkMode::Default,
            1 | 3 => LinkMode::Clobber,
            _ => LinkMode::SaveIn(&scratch),
        },
        target_register: via.then_some(&target),
        ..Options::default()
    };
    let payload = [p::Instruction::Addiu {
        rt: R::T0,
        rs: R::ZERO,
        immediate: 0x55,
    }];
    let outputs = [if saved { scratch } else { Gpr(R::RA) }, target];
    let count = usize::from(allowed) + usize::from(via);
    let hook = Hook::<p::PsxR3000A> {
        entry: 0x8001_0000,
        trampoline: if via { 0x9001_8000 } else { 0x8001_0100 },
        original: &original,
        free: FREE,
        payload: if work { &payload } else { &[] },
        outputs: &outputs[..count],
        stack_budget: 0,
        entries: &[],
        retained: &[],
    };
    observe(hook, &opts, |a| *a)
}

pub(super) fn compare(rows: &mut Rows) {
    v30(rows);
    native::<w::W65C816M16X16>(rows, 0);
    native::<w::W65C816M16X8>(rows, 1);
    native::<w::W65C816M8X16>(rows, 2);
    native::<w::W65C816M8X8>(rows, 3);
    for (is_psx, num) in [(false, 3), (true, 5)] {
        for n in 1..=7 {
            for route in 0..num {
                for work in [false, true] {
                    for allowed in [false, true] {
                        let actual = if is_psx {
                            psx(n, route, work, allowed)
                        } else {
                            sh(n, route, work, allowed)
                        };
                        rows.check(
                            "delayed-plan",
                            &[is_psx.into(), n, route, work.into(), allowed.into()],
                            actual,
                        );
                    }
                }
            }
        }
    }
}
