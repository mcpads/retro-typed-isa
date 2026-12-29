//! NEC V Series U11301E, REP and comparison prefixes, pp. 124–128.
//! Keep the read order observable. V30MZ hardware manual p. 15 and
//! SingleStepTests/v30 at 2ba1d259, A6/A7, distinguish the processors.
use super::Rows;
use program_analysis::{
    ByteSpan,
    alignment::Error,
    memory::{
        Policy, Reason,
        strings::{Event, Flags, Operation, Repeat, Role},
    },
};
use typed_isa_core::{AccessKind, AccessOccurrence, TypedIsa};
use v30::{
    AnalysisPoint, CodeLocation, Flag, InterruptState,
    Location::{self, Register16 as Word, SegmentRegister as Segment},
    Register16 as R,
    SegmentRegister::{DS, ES, SS},
    V30,
};
use v30mz::V30Mz;

const PC: CodeLocation = CodeLocation {
    seg: 0x3456,
    off: 0x100,
};
const AT: AnalysisPoint = AnalysisPoint::new(PC, InterruptState::Enabled);
const BUS_SIZE: u32 = 1 << 20;
const MOVSW: [u8; 2] = [0xf3, 0xa5];

fn decode<S: TypedIsa<CodeLocation = CodeLocation>>(raw: &[u8]) -> S::Instruction {
    let decoded = S::decode_one(raw, &PC).unwrap();
    assert_eq!(decoded.source().as_slice(), raw);
    assert_eq!(
        S::encode_one(decoded.instruction(), &PC)
            .unwrap()
            .as_slice(),
        raw
    );
    decoded.into_instruction()
}

fn plan(
    cpu: u32,
    raw: &[u8],
    read: impl Fn(&Location) -> Option<u32> + Copy,
) -> Result<Repeat, Error> {
    match cpu {
        0 => Repeat::v30(&decode::<V30>(raw), &AT, read),
        1 => Repeat::v30mz(&decode::<V30Mz>(raw), &AT, read),
        _ => unreachable!(),
    }
}

fn except(address: u32) -> Vec<ByteSpan> {
    if address == BUS_SIZE {
        return vec![ByteSpan::new(0, BUS_SIZE).unwrap()];
    }
    [
        ByteSpan::new(0, address),
        ByteSpan::new(address + 1, BUS_SIZE - address - 1),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn index(events: &[Event], event: Event) -> u32 {
    events
        .iter()
        .position(|e| *e == event)
        .expect("event in trace") as u32
}

fn permissions(repeat: &Repeat, events: &[Event], last: u32) -> [u32; 5] {
    let bus: &[ByteSpan] = &[ByteSpan::new(0, BUS_SIZE).unwrap()];
    let hole = except(last);
    let zero = except(0);
    [
        (bus, bus),
        (bus, &[][..]),
        (&[][..], bus),
        (&hole, &hole),
        (&zero, &zero),
    ]
    .map(|(readable, writable)| {
        let policy = Policy {
            readable,
            writable,
            protected: &[],
        };
        match repeat.verify_memory(&policy) {
            Ok(()) => events.len() as u32,
            Err(failure) => {
                assert_eq!(
                    failure.reason,
                    Reason::Outside {
                        bytes: failure.event.access.bytes
                    }
                );
                index(events, failure.event)
            }
        }
    })
}

// Columns are the three unsigned outcomes (greater, less, equal) and the
// impossible equal-with-borrow pair. A zero trip leaves *all* inputs intact.
fn check_flags(flags: Flags, comparison: bool, rep: u8, k: u16, cx: u16) {
    const PAIRS: [(bool, bool); 4] = [(false, false), (false, true), (true, false), (true, true)];
    for before in PAIRS {
        let expected = if !comparison || k == 0 {
            PAIRS.map(|after| after == before)
        } else if k == cx {
            [true, true, true, false]
        } else {
            match rep {
                0xf3 => [true, true, false, false],  // REPE stopped unequal
                0xf2 => [false, false, true, false], // REPNE stopped equal
                0x65 => [true, false, true, false],  // REPC stopped without borrow
                0x64 => [false, true, false, false], // REPNC stopped with borrow
                _ => unreachable!(),
            }
        };
        assert_eq!(PAIRS.map(|after| flags.permits(before, after)), expected);
    }
}

fn observations(
    result: Result<Repeat, Error>,
    expected: &[u32],
    operation: Operation,
    rep: u8,
    width: u8,
    count: u16,
) -> Vec<u32> {
    let r = match result {
        Err(Error::Unsupported) => return vec![1],
        Err(Error::Unresolved) => return vec![2],
        Err(error) => panic!("unexpected string analysis error {error}"),
        Ok(r) => r,
    };
    assert_eq!(expected[0], 0);
    assert_eq!(r.operation(), operation);
    assert_eq!(r.width(), width);
    let comparison = matches!(operation, Operation::Compare | Operation::Scan);
    let events: Vec<_> = r.events().collect();
    let mut fields = vec![0, events.len() as u32];
    for event in &events {
        let bytes = event.access.bytes;
        fields.extend([
            u32::from(event.iteration),
            u32::from(event.role == Role::Destination),
            u32::from(event.offset),
            u32::from(event.access.kind == AccessKind::Write),
            bytes.first(),
            bytes.last() - bytes.first() + 1,
        ]);
        assert_eq!(
            event.occurrence == AccessOccurrence::Conditional,
            comparison && event.iteration != 0,
        );
    }

    // Check all candidate lengths, including those outside the reported
    // interval and one past the original count.
    let mut stops = Vec::new();
    for k in 0..=count + 1 {
        let exit = r.exit(k);
        assert_eq!(r.lengths().contains(&k), exit.is_some());
        let Some(exit) = exit else { continue };
        check_flags(exit.flags, comparison, rep, k, count);
        let (compared, zero, carry) = match exit.flags {
            Flags::Unchanged => (0, 2, 2),
            Flags::Compared { zero, carry } => {
                (1, zero.map_or(2, u32::from), carry.map_or(2, u32::from))
            }
        };
        stops.push([
            u32::from(k),
            u32::from(exit.cx),
            exit.si.map_or(0x10000, u32::from),
            exit.di.map_or(0x10000, u32::from),
            compared,
            zero,
            carry,
        ]);
    }
    assert_eq!(r.lengths().count(), stops.len());
    fields.push(stops.len() as u32);
    fields.extend(stops.into_iter().flatten());
    if let Some(dep) = r.first_dependency() {
        fields.extend([
            1,
            index(&events, dep.write),
            index(&events, dep.read),
            dep.address,
        ]);
    } else {
        fields.push(0);
    }

    // The policy probe is selected by the independent trace. A displaced
    // access cannot move its own prohibition. Empty traces use a sentinel.
    let last = events.last().map_or(BUS_SIZE, |e| e.access.bytes.last());
    fields.push(last);
    fields.extend(permissions(&r, &events, expected[expected.len() - 6]));
    fields
}

fn cases(rows: &mut Rows, cpu: u32, opcode: u8, operation: Operation, rep: u8, prefix: u8) {
    let width = 1 + (opcode & 1);
    let raw = [prefix, rep, opcode];
    let raw = &raw[usize::from(prefix == 0)..];
    for direction in [0, 1] {
        let next = if direction == 0 {
            0x200 + u16::from(width)
        } else {
            0x200 - u16::from(width)
        };
        let edge = if direction == 0 { 0xfffd } else { 1 };
        // CX, SI, DI, DS, ES. Seed 3 places a write on the address
        // of a later read. Seed 4 reaches an odd boundary on step 2.
        let seeds: [[u16; 5]; 6] = [
            [0, 0xffff, 0xffff, 0xffff, 0x1000],
            [1, 15, 31, 0xffff, 0xffff],
            [3, 0xfffe, 0, 0xffff, 0x1000],
            [3, 0x200, next, 0x1000, 0x1000],
            [3, edge, edge, 0xffff, 0x1000],
            [1, 0xffff, 0xffff, 0xffff, 0x1000],
        ];
        for (seed, values) in seeds.into_iter().enumerate() {
            let [cx, si, di, ds, es] = values;
            let ss = 0x2000;
            let key = [
                cpu,
                opcode.into(),
                rep.into(),
                prefix.into(),
                direction,
                seed as u32,
                cx.into(),
                si.into(),
                di.into(),
                ds.into(),
                es.into(),
                ss,
                PC.seg.into(),
            ];
            let read = |loc: &Location| {
                Some(match *loc {
                    Word(R::CX) => cx.into(),
                    Word(R::SI) => si.into(),
                    Word(R::DI) => di.into(),
                    Segment(DS) => ds.into(),
                    Segment(ES) => es.into(),
                    Segment(SS) => ss,
                    Location::Flag(Flag::Direction) => direction,
                    _ => return None,
                })
            };
            let expected = rows.expected("segmented-string", &key);
            let actual = observations(plan(cpu, raw, read), &expected, operation, rep, width, cx);
            assert_eq!(actual, expected, "segmented-string {key:x?}");
        }
    }
}

// Resolve REP MOVSW from partial entry facts. Nonzero CX needs all six
// inputs, while zero CX needs no address or direction at all.
fn partial_inputs(cpu: u32) {
    let inputs = [
        Word(R::CX),
        Word(R::SI),
        Word(R::DI),
        Segment(DS),
        Segment(ES),
        Location::Flag(Flag::Direction),
    ];
    for missing in &inputs {
        let read = |loc: &Location| {
            (loc != missing && inputs.contains(loc)).then_some(u32::from(*loc == Word(R::CX)))
        };
        assert_eq!(plan(cpu, &MOVSW, read).unwrap_err(), Error::Unresolved);
    }
    let empty = plan(cpu, &MOVSW, |loc| (*loc == Word(R::CX)).then_some(0)).unwrap();
    assert_eq!(empty.events().count(), 0);
    assert_eq!(empty.lengths(), 0..=0);
    let state = empty.exit(0).unwrap();
    assert_eq!(
        (state.cx, state.si, state.di, state.flags),
        (0, None, None, Flags::Unchanged)
    );
}

fn movsw_edges(cpu: u32) {
    let movsw = |cx, si, di, df| {
        plan(cpu, &MOVSW, |loc| match *loc {
            Word(R::CX) => Some(cx),
            Word(R::SI) => Some(si),
            Word(R::DI) => Some(di),
            Segment(DS) => Some(0xffff),
            Segment(ES) => Some(0),
            Location::Flag(Flag::Direction) => Some(df),
            _ => None,
        })
    };
    // FFFF:0020 reads 10h,11h then 12h,13h. A write to 10h,11h in
    // the same iteration is harmless. Moving it one or three bytes
    // forward affects opposite lanes of the second read. With DF set
    // the word order reverses, but byte order within each word does not.
    // FFFF:000D puts the second read at FFFFFh,0 across the bus boundary.
    for (df, si, di, hit) in [
        (0, 0x20, 0x10, None),
        (0, 0x20, 0x11, Some((1, 2, 0x12))),
        (0, 0x20, 0x13, Some((1, 2, 0x13))),
        (1, 0x22, 0x0f, Some((1, 2, 0x10))),
        (1, 0x22, 0x11, Some((1, 2, 0x11))),
        (1, 0x22, 0x12, None),
        (0, 0x0d, 0, Some((1, 3, 0))),
    ] {
        let r = movsw(2, si, di, df).unwrap();
        let events: Vec<_> = r.events().collect();
        let observed = r
            .first_dependency()
            .map(|d| (index(&events, d.write), index(&events, d.read), d.address));
        assert_eq!(observed, hit, "MOVSW SI={si:x} DI={di:x}");
    }
    // FFFFh is a valid *final* SI. Only the next access would straddle.
    let last = movsw(1, 0xfffd, 0, 0).unwrap();
    assert_eq!(last.exit(1).unwrap().si, Some(0xffff));
    assert_eq!(movsw(2, 0xfffd, 0, 0).unwrap_err(), Error::Unsupported);
}

pub(super) fn compare(rows: &mut Rows) {
    use Operation::*;
    for cpu in [0, 1] {
        partial_inputs(cpu);
        movsw_edges(cpu);
        for (opcode, operation) in [
            (0xa4, Move),
            (0xa5, Move),
            (0xa6, Compare),
            (0xa7, Compare),
            (0xaa, Store),
            (0xab, Store),
            (0xac, Load),
            (0xad, Load),
            (0xae, Scan),
            (0xaf, Scan),
        ] {
            let repeats: &[u8] = match operation {
                Compare | Scan if cpu == 0 => &[0xf3, 0xf2, 0x65, 0x64],
                Compare | Scan => &[0xf3, 0xf2],
                _ => &[0xf3],
            };
            let prefixes: &[u8] = match operation {
                Move | Compare | Load => &[0, 0x36, 0x2e],
                Store | Scan => &[0],
            };
            for &repeat in repeats {
                for &prefix in prefixes {
                    cases(rows, cpu, opcode, operation, repeat, prefix);
                }
            }
        }
    }
}
