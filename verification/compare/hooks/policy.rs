//! Exercise explicit grants, mapped aliases, liveness and matched saves.
use super::Rows;
use checked_trampoline::{Error, Hook, Memory, Options};
use typed_isa_core::AccessKind;
use v30 as v;
use w::CodeLocation as Address;
use w65c816 as w;

const READ: u32 = 0x7e2000;
const WRITE: u32 = READ + 2;
const STACK: [u32; 3] = [0x1ffd, 0x1ffe, 0x1fff];

fn address(a: u32) -> Address {
    Address::new((a >> 16) as u8, a as u16)
}
fn point(a: u32) -> w::AnalysisPoint {
    w::AnalysisPoint::new(address(a), w::CpuMode::NATIVE_M16_X16)
}
fn grants(mask: u32, mirror: u32) -> Vec<u32> {
    (0..4)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (READ + i) ^ mirror)
        .collect()
}
fn data(src: u32, read: &[u32], write: &[u32], stack: &[u32], mapping: Option<(u32, u32)>) -> bool {
    let bytes = [0xaf, src as u8, (src >> 8) as u8, (src >> 16) as u8];
    let payload = [w::Instruction::new(
        w::Mnemonic::Sta,
        w::AddressingMode::AbsoluteLong,
        w::Operand::Long(WRITE),
    )];
    let h = Hook::<w::W65C816M16X16> {
        entry: point(0x808000),
        trampoline: point(0x818000),
        original: &bytes,
        free: &[0; 16],
        payload: &payload,
        outputs: &[],
        stack_budget: 3,
        entries: &[point(0x3000)],
        retained: &[],
    };
    let locations = |xs: &[u32]| xs.iter().copied().map(address).collect::<Vec<_>>();
    let (read, write, stack) = (locations(read), locations(write), locations(stack));
    let opts = Options {
        memory: Some(Memory {
            read: &read,
            write: &write,
            stack: &stack,
        }),
        ..Options::default()
    };
    let result = h.check_with(
        &opts,
        |a| a.to_u32() & 0x7f_ffff,
        |reference| {
            let w::Reference::Data {
                address: a,
                byte_len: 2,
            } = *reference
            else {
                panic!("{reference:?}")
            };
            let k = mapping.filter(|(t, _)| *t == a).map_or(0, |(_, k)| k);
            Some(match k {
                0 => locations(&[a, a + 1]),
                1 => vec![],
                2 => locations(&[a]),
                3 => locations(&[a + 1, a]),
                4 => locations(&[a, a]),
                _ => locations(&[a + 1, a + 2]),
            })
        },
    );
    match result {
        Ok(plan) => {
            assert_eq!(plan.stack_peak, 3);
            assert_eq!(plan.resume, point(0x808004));
            assert_eq!(plan.accesses.len(), 2);
            for (i, (kind, a)) in [(AccessKind::Write, WRITE), (AccessKind::Read, src)]
                .into_iter()
                .enumerate()
            {
                let op = &plan.accesses[i];
                assert_eq!((op.instruction, op.kind), (i, kind));
                assert_eq!(op.addresses, locations(&[a, a + 1]));
            }
            true
        }
        Err(Error::Memory(0 | 1) | Error::Overlap) => false,
        Err(e) => panic!("{e:?}"),
    }
}

fn permissions(rows: &mut Rows) {
    for r in 0..16 {
        for w in 0..16 {
            let expected = rows.expected("data-grant", &[r, w]);
            for mirror in [0, 0x800000] {
                let got = data(READ, &grants(r, mirror), &grants(w, mirror), &STACK, None);
                assert_eq!(expected, [u32::from(got)], "data-grant {r} {w} {mirror}");
            }
        }
    }
    let reads = [READ, READ + 1];
    let writes = [WRITE, WRITE + 1];
    for a in [
        READ, 0x7fff, 0x808003, 0x808004, 0x817fff, 0x818008, 0x818009, 0x1ffc, 0x800fff, 0x803000,
        0x7e2001, 0x1fff,
    ] {
        let got = data(a, &[a, a + 1], &writes, &STACK, None);
        rows.check("data-alias", &[a], [got.into()]);
    }
    for a in [
        0, 0x1ffd, 0x801ffe, 0x808001, 0x818008, 0x8004, 0x3000, READ, WRITE,
    ] {
        let stack = [a, 0x1ffe, 0x1fff];
        let got = data(READ, &reads, &writes, &stack[usize::from(a == 0)..], None);
        rows.check("data-stack", &[a], [got.into()]);
    }
    for a in [READ, WRITE] {
        for k in 0..6 {
            let got = data(READ, &reads, &writes, &STACK, Some((a, k)));
            rows.check("data-order", &[a, k], [got.into()]);
        }
    }
}

fn original(n: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    for k in [n / 9, n / 3 % 3, n % 3] {
        // NOP, MOV AX,1234h or CMP AL,7.
        bytes.extend_from_slice(match k {
            0 => &[0x90][..],
            1 => &[0xb8, 0x34, 0x12],
            _ => &[0x3c, 7],
        });
    }
    bytes
}

fn operations(k: u32) -> Vec<v::Instruction> {
    use v::{Instruction::*, Operand::*, Register16 as R};
    let push = |r| Push { src: Reg16(r) };
    let pop = |r| Pop { dest: Reg16(r) };
    let put = Mov {
        dest: Reg16(R::AX),
        src: Imm16(0x6789),
    };
    match k {
        0 => vec![put],
        1 => vec![push(R::AX), put, pop(R::AX)],
        2 => vec![push(R::AX), put, pop(R::BX)],
        3 => vec![push(R::AX), put],
        4 => vec![push(R::AX), push(R::BX), put, pop(R::BX), pop(R::AX)],
        5 => vec![push(R::AX), push(R::BX), put, pop(R::AX), pop(R::BX)],
        _ => vec![put, pop(R::AX)],
    }
}

fn clobbers(rows: &mut Rows) {
    let views = [
        vec![],
        vec![v::Location::Register16(v::Register16::AX)],
        vec![v::Location::Register8(v::Register8::AL)],
    ];
    let at = |off| {
        v::AnalysisPoint::new(
            v::CodeLocation { seg: 0x1000, off },
            v::InterruptState::Enabled,
        )
    };
    for pattern in 0..27 {
        let bytes = original(pattern);
        for k in 0..7 {
            let payload = operations(k);
            for (o, outputs) in views.iter().enumerate() {
                for (p, preserve) in views.iter().enumerate() {
                    let opts = Options {
                        preserve,
                        ..Options::default()
                    };
                    for budget in 1..=6 {
                        let h = Hook::<v::V30> {
                            entry: at(0x100),
                            trampoline: at(0x200),
                            original: &bytes,
                            free: &[0; 32],
                            payload: &payload,
                            outputs,
                            stack_budget: budget,
                            entries: &[],
                            retained: &[],
                        };
                        let peak = match h.check_with(&opts, |a| a.linear(), |_| None) {
                            Ok(plan) => plan.stack_peak,
                            Err(
                                Error::Protected(_)
                                | Error::Stack(_)
                                | Error::Budget(_)
                                | Error::Live(..),
                            ) => 0,
                            Err(e) => panic!("{pattern} {k} {e:?}"),
                        };
                        rows.check(
                            "payload",
                            &[pattern, k, o as u32, p as u32, budget as u32],
                            [peak as u32],
                        );
                    }
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    permissions(rows);
    clobbers(rows);
}
