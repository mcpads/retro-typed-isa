//! Independent observations and corrupted copies of the same recordings.
use checked_trampoline::{
    Hook, LinkMode, Memory, Options,
    trace::{
        DataEvent, Mismatch, NativeRegisters, PsxRegisters, Recording, Run, Sample, Sh2Registers,
    },
};
use psx_r3000a::{Location as PL, PsxR3000A as P, Register as R};
use sh2::Sh2;
use typed_isa_core::AccessKind;
use w65c816 as w;

#[test]
fn v30_payload_store_and_replayed_read_observe_the_same_physical_word() {
    use checked_trampoline::trace::V30Registers;
    use typed_isa_core::TypedIsa;
    use v30::{
        AnalysisPoint, CodeLocation, InterruptState, Location, Reference, Register16 as R,
        SegmentRegister as G, V30,
    };
    let addr = |off| CodeLocation { seg: 0x1000, off };
    let point = |off| AnalysisPoint::new(addr(off), InterruptState::Enabled);
    // MOV ES:[DI],BX precedes MOV AX,[SI] and CMP AL,34h.
    let store = [0x26, 0x89, 0x1d];
    let payload = V30::decode_one(&store, &addr(0x200)).unwrap();
    let h = Hook::<V30> {
        entry: point(0x100),
        trampoline: point(0x200),
        original: &[0x8b, 4, 0x3c, 0x34],
        free: &[0; 16],
        payload: std::slice::from_ref(payload.instruction()),
        outputs: &[],
        stack_budget: 2,
        entries: &[],
        retained: &[],
    };
    let read = [addr(0x300), addr(0x301)];
    let write = [0x400, 0x401].map(|off| CodeLocation { seg: 0xff0, off });
    let stack = [addr(0x5fe), addr(0x5ff)];
    let opts = Options {
        bindings: &[
            (Location::SegmentRegister(G::DS), 0x1000),
            (Location::SegmentRegister(G::ES), 0xff0),
            (Location::Register16(R::SI), 0x300),
            (Location::Register16(R::DI), 0x400),
        ],
        memory: Some(Memory {
            read: &read,
            write: &write,
            stack: &stack,
        }),
        ..Options::default()
    };
    let check = |bx: u16, flags| {
        let sample = |off, bytes: &[u8], ax, flags| {
            let called = off >= 0x200;
            Sample::<V30> {
                pc: addr(off),
                bytes: bytes.to_vec(),
                sp: if called { 0x5fe } else { 0x600 },
                stack: if called { vec![3, 1] } else { vec![] },
                registers: V30Registers {
                    general: [ax, 0, 0, bx, 0, 0x300, 0x400],
                    segments: [0x1000, 0x1000, 0xff0],
                    flags,
                },
            }
        };
        let a = [
            sample(0x100, &h.original[..2], 0, 0x202),
            sample(0x102, &h.original[2..], 0x1234, 0x202),
            sample(0x104, &[], 0x1234, 0x246),
        ];
        let b = [
            sample(0x100, &[0xe8, 0xfd, 0], 0, 0x202),
            sample(0x200, &store, 0, 0x202),
            sample(0x203, &h.original[..2], 0, 0x202),
            sample(0x205, &h.original[2..], 0x1234, 0x202),
            sample(0x207, &[0xc3], 0x1234, flags),
            sample(0x103, &[0x90], 0x1234, 0x246),
            a[2].clone(),
        ];
        let load = |off| DataEvent {
            pc: addr(off),
            kind: AccessKind::Read,
            addresses: read.to_vec(),
            bytes: vec![0x34, 0x12],
        };
        let save = DataEvent {
            pc: addr(0x200),
            kind: AccessKind::Write,
            addresses: write.to_vec(),
            bytes: bx.to_le_bytes().to_vec(),
        };
        h.compare_recorded(
            &opts,
            |p| p.linear(),
            |r| match r {
                Reference::Memory { offset: 0x300, .. } => Some(read.to_vec()),
                Reference::Memory { offset: 0x400, .. } => Some(write.to_vec()),
                _ => None,
            },
            Recording {
                samples: &a,
                data: &[load(0x100)],
            },
            Recording {
                samples: &b,
                data: &[save, load(0x203)],
            },
            &[],
        )
    };
    check(0x1234, 0x246).unwrap();
    // Both recordings still agree on the load, but the store just changed it.
    assert!(matches!(
        check(0x1334, 0x246),
        Err(Mismatch::Memory(Run::Hooked, 1, _))
    ));
    // CMP may update arithmetic flags, never the direction flag.
    assert!(matches!(
        check(0x1234, 0x646),
        Err(Mismatch::Sample(Run::Hooked, 4, _))
    ));
}

#[test]
fn psx_latched_return_address_and_visible_link_are_independent_observations() {
    let ra = PL::Gpr(R::RA);
    let h = Hook::<P> {
        entry: 0x8001_0000,
        trampoline: 0x8001_0100,
        original: &[0; 8],
        free: &[0; 24],
        payload: &[],
        outputs: &[ra],
        stack_budget: 0,
        entries: &[],
        retained: &[],
    };
    let sample = |pc, bytes: &[u8], link, delay_target| {
        let mut gpr = [0; 32];
        gpr[31] = link;
        gpr[29] = 0x801f_0000;
        Sample::<P> {
            pc,
            bytes: bytes.to_vec(),
            sp: gpr[29],
            stack: vec![],
            registers: PsxRegisters {
                gpr,
                hi_lo: [0; 2],
                delay_target,
                pending_load: None,
            },
        }
    };
    let a = [
        sample(h.entry, &[0; 4], 17, None),
        sample(h.entry + 4, &[0; 4], 17, None),
        sample(h.entry + 8, &[], 17, None),
    ];
    let link = h.entry + 8;
    let b = [
        sample(h.entry, &[0x40, 0x40, 0, 0x0c], 17, None),
        sample(h.entry + 4, &[0; 4], link, Some(h.trampoline)),
        sample(h.trampoline, &[0; 4], link, None),
        sample(h.trampoline + 4, &[0; 4], link, None),
        sample(h.trampoline + 8, &[8, 0, 0xe0, 3], link, None),
        sample(h.trampoline + 12, &[0; 4], link, Some(link)),
        sample(link, &[], link, None),
    ];
    let opts = Options {
        link: LinkMode::Clobber,
        ..Options::default()
    };
    let check = |input: &[_]| h.compare_with(&opts, |p| *p, |_| None, &a, input, &[(ra, link)]);
    check(&b).unwrap();
    for (i, change) in [
        (
            0,
            (|s: &mut Sample<P>| s.registers.pending_load = Some(R::T0)) as fn(&mut Sample<P>),
        ),
        (1, |s| s.registers.gpr[31] = 17),
        (1, |s| s.registers.delay_target = None),
        (2, |s| s.registers.gpr[0] = 1),
        (3, |s| s.registers.gpr[29] += 4),
        (4, |s| s.registers.hi_lo[0] = 1),
        (5, |s| s.registers.delay_target = Some(s.pc + 4)),
        (6, |s| s.registers.pending_load = Some(R::RA)),
    ] {
        let mut bad = b.clone();
        change(&mut bad[i]);
        assert!(matches!(check(&bad),Err(Mismatch::Sample(Run::Hooked,j,_)) if i==j));
    }
}

#[test]
fn sh2_relocated_word_must_be_the_observed_big_endian_signed_value() {
    let h = Hook::<Sh2> {
        entry: 0x1000,
        trampoline: 0x1100,
        original: &[0x91, 0xf0, 0, 9],
        free: &[0; 16],
        payload: &[],
        outputs: &[],
        stack_budget: 0,
        entries: &[],
        retained: &[],
    };
    let word = [0x11e4, 0x11e5];
    let opts = Options {
        memory: Some(Memory {
            read: &word,
            write: &[],
            stack: &[],
        }),
        ..Options::default()
    };
    let sample = |pc, bytes: &[u8], r1, delay_target| {
        let mut gpr = [0; 16];
        gpr[1] = r1;
        Sample::<Sh2> {
            pc,
            bytes: bytes.to_vec(),
            sp: 0,
            stack: vec![],
            registers: Sh2Registers {
                gpr,
                pr: 17,
                sr: 0,
                gbr: 0,
                vbr: 0,
                mac: [0; 2],
                delay_target,
            },
        }
    };
    let x = 0xffff_8123;
    let a = [
        sample(0x1000, &[0x91, 0xf0], 0, None),
        sample(0x1002, &[0, 9], x, None),
        sample(0x1004, &[], x, None),
    ];
    let b = [
        sample(0x1000, &[0xa0, 0x7e], 0, None),
        sample(0x1002, &[0, 9], 0, Some(0x1100)),
        sample(0x1100, &[0x91, 0x70], 0, None),
        sample(0x1102, &[0, 9], x, None),
        sample(0x1104, &[0xaf, 0x7e], x, None),
        sample(0x1106, &[0, 9], x, Some(0x1004)),
        a[2].clone(),
    ];
    let data = |pc| DataEvent {
        pc,
        kind: AccessKind::Read,
        addresses: word.to_vec(),
        bytes: vec![0x81, 0x23],
    };
    let check = |s: &[_], events: &[_]| {
        h.compare_recorded(
            &opts,
            |p| *p,
            |_| Some(word.to_vec()),
            Recording {
                samples: &a,
                data: &[data(0x1000)],
            },
            Recording {
                samples: s,
                data: events,
            },
            &[],
        )
    };
    check(&b, &[data(0x1100)]).unwrap();
    let mut bad = b.clone();
    bad[1].registers.delay_target = None;
    assert!(matches!(
        check(&bad, &[data(0x1100)]),
        Err(Mismatch::Sample(Run::Hooked, 1, _))
    ));
    let mut wrong = data(0x1100);
    wrong.bytes.reverse();
    assert!(matches!(check(&b, &[wrong]), Err(Mismatch::Memory(..))));
    assert!(matches!(check(&b, &[]), Err(Mismatch::Memory(..))));
}

#[test]
fn indexed_replay_compares_data_registers_and_the_actual_stack_grant() {
    type W = w::W65C816M16X16;
    use w::{CodeLocation as C, Location::Register, RegisterLocation::*, Width::Sixteen};
    let loc = C::new;
    let point = |bank| w::AnalysisPoint::new(loc(bank, 0x8000), w::CpuMode::NATIVE_M16_X16);
    let h = Hook::<W> {
        entry: point(0x80),
        trampoline: point(0x81),
        original: &[0xb9, 0x20, 0, 0x9d, 0x10, 0],
        free: &[0; 16],
        payload: &[],
        stack_budget: 3,
        outputs: &[],
        entries: &[],
        retained: &[],
    };
    let sample = |bank, off, bytes: &[u8], c| {
        let called = bank == 0x81;
        Sample::<W> {
            pc: loc(bank, off),
            bytes: bytes.to_vec(),
            sp: if called { 0x1ffc } else { 0x1fff },
            stack: if called { vec![3, 0x80, 0x80] } else { vec![] },
            registers: NativeRegisters {
                c,
                x: 0x200,
                y: 0x300,
                d: 0,
                dbr: 0x7e,
                p: 0,
                e: false,
            },
        }
    };
    let a = [
        sample(0x80, 0x8000, &h.original[..3], 1),
        sample(0x80, 0x8003, &h.original[3..], 0x1234),
        sample(0x80, 0x8006, &[], 0x1234),
    ];
    let b = [
        sample(0x80, 0x8000, &[0x22, 0, 0x80, 0x81], 1),
        sample(0x81, 0x8000, &h.original[..3], 1),
        sample(0x81, 0x8003, &h.original[3..], 0x1234),
        sample(0x81, 0x8006, &[0x6b], 0x1234),
        sample(0x80, 0x8004, &[0xea], 0x1234),
        sample(0x80, 0x8005, &[0xea], 0x1234),
        a[2].clone(),
    ];
    let read = [loc(0x7e, 0x320), loc(0x7e, 0x321)];
    let write = [loc(0x7e, 0x210), loc(0x7e, 0x211)];
    let stack = [loc(0, 0x1ffd), loc(0, 0x1ffe), loc(0, 0x1fff)];
    let events = |bank| {
        [
            DataEvent {
                pc: loc(bank, 0x8000),
                kind: AccessKind::Read,
                addresses: read.to_vec(),
                bytes: vec![0x34, 0x12],
            },
            DataEvent {
                pc: loc(bank, 0x8003),
                kind: AccessKind::Write,
                addresses: write.to_vec(),
                bytes: vec![0x34, 0x12],
            },
        ]
    };
    let projection = |r: &w::Reference| match *r {
        w::Reference::Data {
            address: 0x7e0320, ..
        } => Some(read.to_vec()),
        w::Reference::Data {
            address: 0x7e0210, ..
        } => Some(write.to_vec()),
        _ => None,
    };
    let check = |input: &[_], samples: &[_], output: &[_], stack: &[_]| {
        let opts = Options {
            memory: Some(Memory {
                read: &read,
                write: &write,
                stack,
            }),
            bindings: &[
                (Register(DataBank), 0x7e),
                (Register(X(Sixteen)), 0x200),
                (Register(Y(Sixteen)), 0x300),
            ],
            ..Options::default()
        };
        h.compare_recorded(
            &opts,
            |p| *p,
            projection,
            Recording {
                samples: &a,
                data: input,
            },
            Recording {
                samples,
                data: output,
            },
            &[],
        )
    };
    let input = events(0x80);
    let output = events(0x81);
    check(&input, &b, &output, &stack).unwrap();
    for n in 0..7 {
        let mut data = output.to_vec();
        match n {
            0 => data[1].pc = loc(0x80, 0x8003),
            1 => data[0].bytes[1] ^= 1,
            2 => data[1].addresses.reverse(),
            3 => data[1].kind = AccessKind::Read,
            4 => data.push(output[1].clone()),
            5 => data.reverse(),
            _ => data[0].bytes.clear(),
        }
        assert!(matches!(
            check(&input, &b, &data, &stack),
            Err(Mismatch::Memory(..))
        ));
    }
    let mut bad = b.clone();
    bad[0].registers.x += 1;
    assert!(matches!(
        check(&input, &bad, &output, &stack),
        Err(Mismatch::Sample(Run::Hooked, 0, _))
    ));
    let mut bad = stack;
    bad[0] = loc(0, 0x1ffc);
    assert!(matches!(
        check(&input, &b, &output, &bad),
        Err(Mismatch::Sample(Run::Hooked, 0, _))
    ));
    let mut bad_input = input.clone();
    let mut bad_output = output.clone();
    bad_input[0].bytes[0] ^= 1;
    bad_output[0].bytes[0] ^= 1;
    assert!(matches!(
        check(&bad_input, &b, &bad_output, &stack),
        Err(Mismatch::Memory(..))
    ));
}
