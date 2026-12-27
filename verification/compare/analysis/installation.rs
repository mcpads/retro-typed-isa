//! Logical write policy, physical aliases, exact exit declarations and
//! installed bytes are different contracts. Exercise the public APIs in order.
use super::Rows;
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm as Cpu, Location, ProcessorMode, Register};
use program_analysis::{
    ByteSpan,
    memory::{
        AllowedExit, CompletionError, ExitSite, Image, ImageContract, ImageEntry, ImageError,
        ImagePart, ImageRegion, MappedError, OutputError, Policy, PreparedImage, StorageTarget,
        StorageWindow,
    },
};

const AT: AnalysisPoint = AnalysisPoint::arm(0x100, ProcessorMode::Irq);
const CODE: [(u32, u32); 2] = [(0x100, 0x1581_0000), (0x108, 0xe1a0_0000)];
const WORD: [(u32, [u8; 4]); 1] = [(0x120, [0, 0, 0xaa, 0x55])];

fn span(start: u32, len: u32) -> ByteSpan {
    ByteSpan::new(start, len).unwrap()
}
fn window(start: u32, len: u32, space: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: span(start, len),
        space,
        offset,
    }
}
fn r1() -> Location {
    Location::Register(AT.register_location(Register::new(1).unwrap()))
}

fn mirror(
    image: &PreparedImage<'_, Cpu>,
    split: u32,
    offset: u32,
    space: u32,
    gap: u32,
) -> Vec<u32> {
    let mut windows = vec![
        window(0x300, split, 0, 64),
        window(0x400, 4, 0, 36),
        window(0x108, 4, 0, 4),
        window(0x120, 4, 0, 8),
        window(0x100, 4, 0, 0),
        window(0x200, 16, 0, 16),
    ];
    let next = split + gap;
    if next < 4 {
        windows.push(window(0x300 + next, 4 - next, space, offset + gap));
    }
    let policy = Policy {
        writable: &[span(0x300, 4)],
        protected: &[span(0x400, 4)],
        ..Policy::default()
    };
    let mapped = image.map_storage(&windows, &policy).unwrap();
    match mapped.verify(AT, &[r1()], &[(r1(), 0x300)]) {
        Ok(_) => vec![0],
        Err(MappedError::Unmapped {
            input: 0,
            operand: 0,
            address,
        }) => vec![1, address],
        Err(MappedError::Alias {
            input: 0,
            operand: 0,
            address,
            alias,
            target,
        }) => {
            let expected = match alias {
                0x100..=0x103 => StorageTarget::Image(ImagePart::Instruction(0)),
                0x108..=0x10b => StorageTarget::Image(ImagePart::Instruction(1)),
                0x120..=0x123 => StorageTarget::Image(ImagePart::Literal(0x120)),
                0x200..=0x20f => StorageTarget::Image(ImagePart::Region(0)),
                0x400..=0x403 => StorageTarget::Protected(0),
                _ => panic!("unexpected alias {alias}"),
            };
            assert_eq!(target, expected);
            vec![2, address, alias]
        }
        Err(e) => panic!("unexpected mapping failure {e:?}"),
    }
}

fn exception(code: &[(u32, arm7tdmi::ArmInstruction)], same: u32, extent: u32) -> [u32; 1] {
    let exceptions: &[ByteSpan] = match extent {
        0 => &[],
        1 => &[span(0x204, 2), span(0x206, 2)],
        _ => &[span(0x204, 4)],
    };
    let regions = [ImageRegion {
        bytes: span(0x200, 16),
        exceptions,
    }];
    let image = Image::<Cpu>::new(code)
        .with_regions(&regions)
        .prepare()
        .unwrap();
    let windows = [
        window(0x100, 12, 0, 0),
        window(0x200, 16, 0, 16),
        window(0x300, 16, 0, 16),
    ];
    let address = if same == 1 { 0x204 } else { 0x304 };
    let policy = Policy {
        writable: &[span(address, 4)],
        ..Policy::default()
    };
    let mapped = image.map_storage(&windows, &policy).unwrap();
    match mapped.verify(AT, &[r1()], &[(r1(), address)]) {
        Ok(_) => [1],
        Err(MappedError::Image(ImageError::Write {
            part: ImagePart::Region(0),
            address: 0x204,
            input: 0,
            operand: 0,
        })) if same == 1 => [0],
        Err(MappedError::Alias {
            target: StorageTarget::Image(ImagePart::Region(0)),
            address: 0x304,
            alias: 0x204,
            input: 0,
            operand: 0,
        }) if same == 0 => [0],
        Err(e) => panic!("unexpected exception result {e:?}"),
    }
}

fn output(image: &PreparedImage<'_, Cpu>, stride: u32, mode: u32, i: usize) -> [u32; 1] {
    let addresses = [
        0x100, 0x101, 0x102, 0x103, 0x108, 0x109, 0x10a, 0x10b, 0x120, 0x121, 0x122, 0x123,
    ];
    let mut fixed = [0; 12];
    fixed[..4].copy_from_slice(&CODE[0].1.to_le_bytes());
    fixed[4..8].copy_from_slice(&CODE[1].1.to_le_bytes());
    fixed[8..].copy_from_slice(&WORD[0].1);
    let pos = |n: usize| (n * stride as usize + 2) % 13;
    let mut snapshot = [0xff; 13];
    for (j, v) in fixed.into_iter().enumerate() {
        snapshot[pos(j)] = v;
    }
    if mode == 4 {
        snapshot[pos(i)] ^= 1;
    } else if mode == 5 {
        snapshot[pos(12)] = 0;
    }
    let result = image.check_output(&snapshot, |addr| {
        let j = addresses.iter().position(|&a| a == addr)?;
        match (j == i, mode) {
            (true, 1) => None,
            (true, 2) => Some(snapshot.len()),
            (true, 3) => Some(pos(j - 1)),
            _ => Some(pos(j)),
        }
    });
    if let Err(e) = result {
        let address = addresses[i];
        let part = [
            ImagePart::Instruction(0),
            ImagePart::Instruction(1),
            ImagePart::Literal(0x120),
        ][i / 4];
        let expected = match mode {
            1 => OutputError::Unmapped { part, address },
            2 => OutputError::Outside {
                part,
                address,
                offset: snapshot.len(),
            },
            3 => OutputError::Collision {
                first: addresses[i - 1],
                second: address,
                offset: pos(i - 1),
            },
            4 => OutputError::Mismatch {
                part,
                address,
                offset: pos(i),
                expected: fixed[i],
                actual: fixed[i] ^ 1,
            },
            _ => panic!("unexpected output error {e:?}"),
        };
        assert_eq!(e, expected);
    }
    [u32::from(result.is_ok())]
}

fn exits(same: u32, likely: u32, mask: u32, view: u32) -> [u32; 1] {
    use allegrex::{Allegrex, AnalysisPoint as P, VfpuPrefixState as V};
    let at = |pc| P::new(pc, V::inactive());
    let branch = if likely == 1 {
        0x5080_0000
    } else {
        0x1080_0000
    };
    let word = branch | if same == 1 { 1 } else { 3 };
    let code =
        [(0x1000, word), (0x1004, 0)].map(|(pc, w)| (pc, allegrex::decode_word(w, pc).unwrap()));
    let image = Image::<Allegrex>::new(&code).prepare().unwrap();
    let entry = ImageEntry {
        point: at(0x1000),
        locations: &[],
        inputs: &[],
    };
    let mut rules = Vec::new();
    for i in (0..3).rev() {
        for _ in 0..mask / 3u32.pow(i) % 3 {
            let site = ExitSite {
                entry: 0,
                input: usize::from(i != 0),
                slot_owner: (i != 0).then_some(0),
            };
            let dest = if i == 2 { 0x1010 } else { 0x1008 };
            rules.push((site, AllowedExit::External(at(dest))));
        }
    }
    let contract = ImageContract {
        exits: &rules,
        old_reads: &[],
    };
    let mut windows = vec![
        window(0x1000, 8, 0, 0),
        window(0x1008, 4, 0, if view == 1 { 7 } else { 8 }),
    ];
    if view != 2 {
        windows.push(window(0x1010, 4, 0, 16));
    }
    let mapped = image.map_storage(&windows, &Policy::default()).unwrap();
    match mapped.verify_complete(&[entry], &contract) {
        Ok(_) => [1],
        Err(
            CompletionError::MissingExit(_)
            | CompletionError::UnusedExit(_)
            | CompletionError::Target(_),
        ) => [0],
        Err(e) => panic!("unexpected completion error {e:?}"),
    }
}

pub(super) fn compare(rows: &mut Rows) {
    let code =
        CODE.map(|(pc, word)| (pc, arm7tdmi::decode_arm_bytes(&word.to_le_bytes()).unwrap()));
    let regions = [ImageRegion {
        bytes: span(0x200, 16),
        exceptions: &[span(0x204, 4)],
    }];
    let image = Image::<Cpu>::new(&code)
        .with_regions(&regions)
        .with_literals(&WORD)
        .prepare()
        .unwrap();
    for split in 1..4 {
        for offset in 0..44 {
            for space in 0..=1 {
                for gap in 0..=1 {
                    rows.check(
                        "mirror",
                        &[split, offset, space, gap],
                        mirror(&image, split, offset, space, gap),
                    );
                }
            }
        }
    }
    for same in 0..=1 {
        for extent in 0..3 {
            rows.check("exception", &[same, extent], exception(&code, same, extent));
        }
    }
    for stride in [1, 3, 7, 12] {
        for mode in 0..6 {
            for i in 0..12 {
                if (mode != 3 || i != 0) && ((mode != 0 && mode != 5) || i == 0) {
                    rows.check(
                        "output",
                        &[stride, mode, i],
                        output(&image, stride, mode, i as usize),
                    );
                }
            }
        }
    }
    for same in 0..=1 {
        for likely in 0..=1 {
            for mask in 0..27 {
                for view in 0..3 {
                    rows.check(
                        "exit",
                        &[same, likely, mask, view],
                        exits(same, likely, mask, view),
                    );
                }
            }
        }
    }
}
