//! Read back a synthetic Thumb stub after placement. Only the first four
//! bytes are code. The caller establishes the address map, the immutable
//! word and the intended destination in Thumb state.

use arm7tdmi::{
    AnalysisPoint, Arm7TdmiThumb, Location, ProcessorMode, ThumbInstruction as I,
    decode_thumb_bytes,
};
use program_analysis::RegisterAnalysis;

const ENTRY: u32 = 0x0800_0102;
const RESUME: u32 = 0x0800_2180;

fn check(image: &[u8; 10]) -> Result<(), &'static str> {
    let load = decode_thumb_bytes(&image[..2]).map_err(|_| "bad load")?;
    let branch = decode_thumb_bytes(&image[2..4]).map_err(|_| "bad branch")?;
    let (I::PcRelativeLoad { destination, .. }, I::BranchExchange { source }) = (load, branch)
    else {
        return Err("expected a literal load and BX");
    };
    if destination.as_register() != source {
        return Err("BX uses a different register");
    }
    // The load is two bytes past a word boundary. Its PC-relative address
    // is resolved by the ISA profile. The pool address comes from the image.
    let entry = AnalysisPoint::thumb(ENTRY, ProcessorMode::Unknown);
    let reg = Location::Register(entry.register_location(source));
    let code = [(ENTRY, load), (ENTRY + 2, branch)];
    let pool = [(ENTRY + 6, image[6..].try_into().unwrap())];
    let facts =
        RegisterAnalysis::<Arm7TdmiThumb>::analyze_with_literals(&code, entry, &[reg], &pool)
            .map_err(|_| "invalid code or literal placement")?;
    let target = facts.before(1, &reg).and_then(|value| value.constant);
    match target {
        Some(word) if word == (RESUME | 1) => Ok(()),
        Some(_) => Err("wrong address or instruction state"),
        None => Err("no proved destination"),
    }
}

fn main() {
    // LDR r3, [PC, #4], BX r3, padding, little-endian pointer.
    let image = [0x01, 0x4b, 0x18, 0x47, 0, 0, 0x81, 0x21, 0, 8];
    check(&image).unwrap();
    println!("The stub targets {RESUME:#010x} in Thumb state.");
    for (offset, bit) in [(6, 1), (6, 2), (0, 1), (2, 8)] {
        let mut changed = image;
        changed[offset] ^= bit;
        let error = check(&changed).expect_err("accepted a broken stub");
        println!("Byte {offset} XOR {bit:#04x} rejected because {error}.");
    }
}
