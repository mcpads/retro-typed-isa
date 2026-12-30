//! External proposals for native V30 and V30MZ. NEC U11301E, MOVBK,
//! CMPBK, REP/REPE, BCWZ, BNE and BNC. Both CPUs require permission
//! for the same two CMPS reads. Their order differs (V30MZ Hardware §1.3).
//! Proposed arrivals are built independently of the string analysis.
use super::Rows;
use program_analysis::{
    ByteSpan, RegisterAnalysis,
    memory::{
        Image, ImageEntry, Policy, StorageWindow,
        strings::{
            Direction::{self, Backward, Forward},
            StringCertificate, StringProfile, StringState,
        },
    },
};
use v30::{
    AnalysisPoint, CodeLocation, InterruptState,
    Location::{Register16 as Word, SegmentRegister as Segment},
    Register16 as R,
    SegmentRegister::{DS, ES},
    V30,
};
use v30mz::V30Mz;

const PC: CodeLocation = CodeLocation { seg: 0, off: 0x100 };
const BUS: u32 = 1 << 20;
const CX: usize = 0;
const SI: usize = 1;
const DI: usize = 2;
const ES_CELL: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Path {
    Reentry,
    Count,
    Flags,
}

impl Path {
    // All instructions are two bytes. The JMP returns to the REP, the
    // conditional jumps leave the inventory, and 88 05 writes DS:DI.
    fn bytes(self) -> &'static [[u8; 2]] {
        match self {
            Self::Reentry => &[[0xf3, 0xa4], [0xeb, 0xfc]],
            Self::Count => &[[0xf3, 0xa6], [0xe3, 2], [0x88, 5]],
            Self::Flags => &[[0xf3, 0xa6], [0x75, 4], [0x73, 2], [0x88, 5]],
        }
    }

    fn variants(self, dir: Option<Direction>, cx: u32) -> impl Iterator<Item = u32> {
        (0..=16).filter(move |id| match id {
            0..=4 => true,
            5 => self == Self::Reentry && cx == 3,
            6 => dir.is_none() && cx == 3,
            7..=11 | 16 => self != Self::Reentry && cx == 3,
            12 => self == Self::Flags && cx == 3,
            13 | 15 => self != Self::Reentry,
            14 => self == Self::Flags && cx == 0,
            _ => unreachable!(),
        })
    }
}

// Literal index pairs after zero, one, two or three bytes. Include both
// crossings of the 16-bit offset boundary, independently of bus wrapping.
fn indices(dir: Direction, done: u32) -> [u32; 2] {
    let pairs = match dir {
        Forward => [[0xfffe, 1], [0xffff, 2], [0, 3], [1, 4]],
        Backward => [[0xfffe, 1], [0xfffd, 0], [0xfffc, 0xffff], [0xfffb, 0xfffe]],
    };
    pairs[done as usize]
}

fn start(dir: Direction, cx: u32) -> StringState {
    StringState {
        direction: dir,
        zero: None,
        carry: None,
        values: [cx, 0xfffe, 1, 0x1111, 0x2222].map(Some).to_vec(),
    }
}

// Build a concrete proposal in PC order. With no comparison, either
// branch may fall through. Continuing REPE requires equality. On the
// last iteration equality and borrow cannot both hold.
fn arrivals(path: Path, dir: Direction, cx: u32, points: &mut [Vec<StringState>]) {
    let initial = start(dir, cx);
    points[0].push(initial.clone());
    if path == Path::Reentry {
        let [si, di] = indices(dir, cx);
        let mut end = initial;
        end.values[..3].copy_from_slice(&[Some(0), Some(si), Some(di)]);
        if cx != 0 {
            points[0].push(end.clone());
        }
        points[1].push(end);
        return;
    }
    if cx == 0 {
        points[1].push(initial.clone());
        if path == Path::Flags {
            points[2].push(initial.clone());
            points[3].push(initial);
        }
        return;
    }
    // Submit the same broad groups on both sides of the width limit.
    // Keep all three unsigned outcomes and omit exact word values.
    let lengths: &[u32] = match cx {
        3 => &[1, 2, 3],
        256 | 257 => std::slice::from_ref(&cx),
        _ => unreachable!(),
    };
    for &n in lengths {
        let mut state = initial.clone();
        if cx >= 256 {
            state.values[..3].fill(None);
        } else {
            let [si, di] = indices(dir, n);
            state.values[..3].copy_from_slice(&[Some(cx - n), Some(si), Some(di)]);
        }
        for (z, c) in [(false, true), (false, false), (true, false)] {
            if z && n < cx {
                continue;
            }
            state.zero = Some(z);
            state.carry = Some(c);
            points[1].push(state.clone());
            if (path == Path::Count && n < cx) || (path == Path::Flags && z) {
                points[2].push(state.clone());
            }
        }
    }
}

fn proposal(path: Path, dir: Option<Direction>, cx: u32, variant: u32) -> StringCertificate {
    let mut states = vec![Vec::new(); path.bytes().len()];
    let first = dir.unwrap_or(Forward);
    arrivals(path, first, cx, &mut states);
    if dir.is_none() {
        arrivals(path, Backward, cx, &mut states);
    }
    match variant {
        0 | 17 => {}
        1 => states[0].retain(|s| *s != start(first, cx)),
        2 => states[1].retain(|s| s.direction != first),
        3 => states[1]
            .iter_mut()
            .for_each(|s| s.values[ES_CELL] = Some(0x2223)),
        4 => {
            for (i, rows) in states.iter_mut().enumerate() {
                for s in rows {
                    if i > 0 || (path == Path::Reentry && s.values[CX] == Some(0)) {
                        s.values[SI] = None;
                    }
                }
            }
        }
        5 => states[0].retain(|s| s.direction != first || s.values[CX] != Some(0)),
        // Swap DI across directions or CX across two stopping lengths.
        6 => {
            for s in &mut states[1] {
                let other = if s.direction == Forward {
                    Backward
                } else {
                    Forward
                };
                s.values[DI] = Some(indices(other, 3 - s.values[CX].unwrap())[1]);
            }
        }
        7 => states[1].retain(|s| s.values[CX] != Some(1)),
        8 => {
            for s in &mut states[1] {
                if let Some(n @ (1 | 2)) = s.values[CX] {
                    s.values[CX] = Some(3 - n);
                }
            }
        }
        // Exchange the flags of an early borrow and a final match.
        9 => {
            for s in &mut states[1] {
                if s.direction == first
                    && ((s.values[CX] == Some(2) && s.carry == Some(true))
                        || (s.values[CX] == Some(0) && s.zero == Some(true)))
                {
                    std::mem::swap(&mut s.zero, &mut s.carry);
                }
            }
        }
        10 | 12 => {
            for s in &mut states[1] {
                if variant == 12 || s.values[CX] == Some(2) {
                    s.zero = None;
                    s.carry = None;
                }
            }
            if variant == 12 {
                states[2] = states[1].clone();
                states[3] = states[1].clone();
            }
        }
        11 => states[2].retain(|s| s.direction != first),
        13 | 15 => {
            let mut extra = start(first, cx);
            extra.values[DI] = (variant == 13).then_some(3);
            states.last_mut().unwrap().push(extra);
        }
        14 => states[3].clear(),
        // Preserve both marginal flag sets but omit the actual borrow.
        // Include the spurious pair downstream as well, isolating this edge.
        16 => {
            let row = states[1]
                .iter_mut()
                .find(|s| s.direction == first && s.values[CX] == Some(0) && s.carry == Some(true))
                .unwrap();
            row.zero = Some(true);
            if path == Path::Flags {
                let extra = row.clone();
                states[2].push(extra.clone());
                states[3].push(extra);
            }
        }
        18 => states[1].retain(|s| s.carry != Some(true)),
        19 => {
            states[1]
                .iter_mut()
                .find(|s| s.zero == Some(true))
                .unwrap()
                .values[CX] = Some(0)
        }
        20 => {
            states[1]
                .iter_mut()
                .find(|s| s.zero == Some(false) && s.carry == Some(false))
                .unwrap()
                .values[SI] = Some(0xfffe)
        }
        _ => unreachable!(),
    }
    for rows in &mut states {
        let mut unique = Vec::new();
        for row in rows.drain(..).rev() {
            if !unique.contains(&row) {
                unique.push(row);
            }
        }
        *rows = unique;
    }
    StringCertificate { states }
}

fn span(first: u32, end: u32) -> ByteSpan {
    ByteSpan::new(first, end - first).unwrap()
}

// Map ES:0003 and DS:0003 to the first and second bytes of the REP.
fn windows() -> [StorageWindow; 5] {
    let view = |first, end, offset| StorageWindow {
        logical: span(first, end),
        space: 0,
        offset,
    };
    [
        view(0, 0x11113, 0),
        view(0x11113, 0x11114, 0x101),
        view(0x11114, 0x22223, 0x11114),
        view(0x22223, 0x22224, 0x100),
        view(0x22224, BUS, 0x22224),
    ]
}

// Grant the entire 20-bit bus, then remove one permission independently.
// The last five write probes refer to the DS-relative MOV after CMPS.
fn grants(index: usize) -> (Vec<ByteSpan>, Vec<ByteSpan>) {
    const READ: [u32; 5] = [0x2110e, 0x11110, 0x2110c, 0x22223, 0x3221f];
    const WRITE: [u32; 7] = [
        0x22223, 0x3221f, 0x11112, 0x11113, 0x11110, 0x2110f, 0x11111,
    ];
    let all = || vec![span(0, BUS)];
    let except = |byte| vec![span(0, byte), span(byte + 1, BUS)];
    match index {
        0 => (all(), all()),
        1 => (vec![], all()),
        2 => (all(), vec![]),
        3..=7 => (except(READ[index - 3]), all()),
        8..=14 => (all(), except(WRITE[index - 8])),
        // The 257th comparison still reads DS:00fe and ES:0101 even
        // when the certificate no longer supplies exact exit words.
        15 => (except(0x1120e), all()),
        16 => (except(0x22321), all()),
        _ => unreachable!(),
    }
}

fn observe<S: StringProfile>(
    path: Path,
    dir: Option<Direction>,
    cx: u32,
    claim: &StringCertificate,
) -> [u32; 2] {
    let code: Vec<_> = path
        .bytes()
        .iter()
        .enumerate()
        .rev()
        .map(|(i, bytes)| {
            let pc = CodeLocation {
                off: PC.off + 2 * i as u16,
                ..PC
            };
            let decoded = S::decode_one(bytes, &pc).unwrap();
            assert_eq!(decoded.source().as_slice(), bytes);
            assert_eq!(
                S::encode_one(decoded.instruction(), &pc)
                    .unwrap()
                    .as_slice(),
                bytes
            );
            (pc, decoded.into_instruction())
        })
        .collect();
    let image = Image::<S>::new(&code).prepare().unwrap();
    let regs = [
        Word(R::CX),
        Word(R::SI),
        Word(R::DI),
        Segment(DS),
        Segment(ES),
    ];
    let inputs: Vec<_> = regs
        .iter()
        .cloned()
        .zip([cx, 0xfffe, 1, 0x1111, 0x2222])
        .collect();
    let entry = ImageEntry::<S> {
        point: AnalysisPoint::new(PC, InterruptState::Enabled),
        locations: &regs,
        inputs: &inputs,
    };
    let base =
        RegisterAnalysis::<S>::analyze_with_inputs(&code, entry.point, &regs, &inputs).unwrap();
    for i in 0..code.len() {
        assert_eq!(base.graph().input_index(i), Some(code.len() - 1 - i));
    }
    let mut result = [0; 2];
    for index in 0..17 {
        let (readable, writable) = grants(index);
        let policy = Policy {
            readable: &readable,
            writable: &writable,
            protected: &[],
        };
        let mapped = image.map_storage(&windows(), &policy).unwrap();
        let plain = claim.check(&base, dir, &policy).is_ok();
        let flat = image
            .check_string_certificate(&entry, dir, claim, &policy)
            .is_ok();
        // None of these flat data addresses overlaps the code.
        assert_eq!(plain, flat, "{} grant {index}", S::PROFILE_ID);
        let aliased = mapped.check_string_certificate(&entry, dir, claim).is_ok();
        result[0] |= u32::from(plain) << index;
        result[1] |= u32::from(aliased) << index;
    }
    result
}

pub(super) fn compare(rows: &mut Rows) {
    let mut check = |path: Path, dir: Option<Direction>, cx, variant| {
        let direction = match dir {
            Some(Forward) => 0,
            Some(Backward) => 1,
            None => 2,
        };
        let key = [path as u32, direction, cx, variant];
        let claim = proposal(path, dir, cx, variant);
        let expected = rows.expected("string-cert", &key);
        for (cpu, actual) in [
            ("V30", observe::<V30>(path, dir, cx, &claim)),
            ("V30MZ", observe::<V30Mz>(path, dir, cx, &claim)),
        ] {
            assert_eq!(actual.as_slice(), expected, "{cpu} string-cert {key:?}");
        }
    };
    for path in [Path::Reentry, Path::Count, Path::Flags] {
        for dir in [Some(Forward), Some(Backward), None] {
            for cx in [0, 3] {
                for variant in path.variants(dir, cx) {
                    check(path, dir, cx, variant);
                }
            }
        }
    }
    for variant in 17..=20 {
        check(Path::Flags, Some(Forward), 257, variant);
    }
    // The equal outcome entails CX = 0 at the exact-width limit.
    // Above it, variant 19 fails to cover the broader obligation.
    check(Path::Flags, Some(Forward), 256, 19);
}
