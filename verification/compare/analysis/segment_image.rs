//! MOV moffs16,AX and MOV moffs32,EAX. Give every data byte its
//! own view and change one at a time. Neither selector supplies a base.
use super::{Rows, operand_policy::decode};
use i386::{
    AddressSize::Bits16, AnalysisPoint, CodeLocation, I386Code16, I386Code32, I386Profile,
    InterruptState, Location,
};
use program_analysis::{
    ByteSpan,
    memory::{
        Image, ImagePart, MappedError, MemoryProfile, Policy, StorageTarget, StorageWindow,
        i386::{Segment, Segments},
    },
};

const PC: CodeLocation = CodeLocation::new(0x18, 0x100);
const DATA: u32 = 0x8040;

fn window(at: u32, n: u32, space: u32, offset: u32) -> StorageWindow {
    StorageWindow {
        logical: ByteSpan::new(at, n).unwrap(),
        space,
        offset,
    }
}

fn check<S>(rows: &mut Rows, raw: &[u8], width: u32)
where
    S: I386Profile + MemoryProfile<Location = Location, AnalysisPoint = AnalysisPoint>,
{
    let body = [
        decode::<S>(PC, raw),
        decode::<S>(CodeLocation::new(0x18, 0x180), &[0x90]),
    ];
    let data = Segment {
        base: 0x8000,
        limit: 0x43,
    };
    let segments = Segments {
        cs_selector: 0x18,
        stack_address_size: Bits16,
        cs: Segment {
            base: 0x4000,
            limit: 0x180,
        },
        ds: data,
        ss: data,
        es: data,
        fs: data,
        gs: data,
    };
    let prepared = Image::<S>::new(&body).prepare_i386(segments).unwrap();
    let at = AnalysisPoint::new(PC, InterruptState::Disabled, Bits16);
    let policy = Policy {
        readable: &[],
        writable: &[ByteSpan::new(DATA, width).unwrap()],
        protected: &[ByteSpan::new(0x5000, 1).unwrap()],
    };
    prepared.verify(at, &[], &[], &policy).unwrap();
    for lane in 0..width {
        let code = (0..raw.len() as u32).map(|byte| Some((0, byte)));
        for dest in code.chain([
            Some((0, 0x80)),
            Some((0, 0x90)),
            None,
            Some((0, 0xa0)),
            Some((1, 0)),
        ]) {
            let mut windows = vec![window(0x4100, 0x81, 0, 0), window(0x5000, 1, 0, 0x90)];
            for offset in 0..width {
                let addr = DATA + offset;
                if offset != lane {
                    windows.push(window(addr, 1, 0, addr));
                } else if let Some((space, value)) = dest {
                    windows.push(window(addr, 1, space, value));
                }
            }
            let checked = prepared
                .map_storage(&windows, &policy)
                .unwrap()
                .verify(at, &[], &[]);
            let granted = match checked {
                Ok(_) => true,
                Err(MappedError::Unmapped {
                    input: 0,
                    operand: 0,
                    address,
                }) => {
                    assert_eq!((address, dest), (DATA + lane, None));
                    false
                }
                Err(MappedError::Alias {
                    input: 0,
                    operand: 0,
                    address,
                    alias,
                    target,
                }) => {
                    assert_eq!(address, DATA + lane);
                    let Some((0, index)) = dest else {
                        panic!("alias in another space")
                    };
                    let expected = match index {
                        0x80 => (0x4180, StorageTarget::Image(ImagePart::Instruction(1))),
                        0x90 => (0x5000, StorageTarget::Protected(0)),
                        n if n < raw.len() as u32 => {
                            (0x4100 + n, StorageTarget::Image(ImagePart::Instruction(0)))
                        }
                        _ => panic!("alias outside protected storage"),
                    };
                    assert_eq!((alias, target), expected);
                    false
                }
                Err(e) => panic!("unrelated refusal {e}"),
            };
            let (space, value) = dest.unwrap_or_default();
            rows.check(
                "i386-image",
                &[width * 8, lane, u32::from(dest.is_some()), space, value],
                [u32::from(granted)],
            );
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    check::<I386Code16>(rows, &[0xa3, 0x40, 0], 2);
    check::<I386Code32>(rows, &[0xa3, 0x40, 0, 0, 0], 4);
}
