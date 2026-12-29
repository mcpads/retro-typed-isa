//! The mapped ARM swap must obtain both logical permissions before
//! reaching each translated byte. Include an otherwise detached instruction.
use super::Rows;
use arm7tdmi::{AnalysisPoint, Arm7TdmiArm, Location, ProcessorMode, Register, decode_arm_bytes};
use program_analysis::{
    ByteSpan,
    memory::{
        Image, ImageError, ImagePart, MappedError, Policy, StorageTarget, StorageWindow, Violation,
    },
};

pub(super) fn compare(rows: &mut Rows) {
    let entry = AnalysisPoint::arm(0x100, ProcessorMode::Irq);
    let reg = |n| Location::Register(entry.register_location(Register::new(n).unwrap()));
    let op = |n: u32| decode_arm_bytes(&n.to_le_bytes()).unwrap();
    let code = [
        (0x104, op(0x1101_2093)),
        (0x180, op(0xe1a0_0000)),
        (0x100, op(0xe350_0000)),
        (0x108, op(0xe12f_ff1e)),
    ];
    let image = Image::<Arm7TdmiArm>::new(&code).prepare().unwrap();
    let word = [ByteSpan::new(0x200, 4).unwrap()];
    let window = |start, n, space, offset| StorageWindow {
        logical: ByteSpan::new(start, n).unwrap(),
        space,
        offset,
    };
    for source in 0..3 {
        let mut inputs = vec![(reg(1), 0x200)];
        if source < 2 {
            inputs.push((reg(0), source));
        }
        for rights in 0..4 {
            let p = Policy {
                readable: if rights & 1 != 0 { &word } else { &[] },
                writable: if rights & 2 != 0 { &word } else { &[] },
                protected: &[],
            };
            for tail in 0..4 {
                let mut windows = vec![
                    window(0x100, 12, 1, 0),
                    window(0x180, 4, 1, 12),
                    window(0x200, 3, 1, 16),
                ];
                match tail {
                    0 => (),
                    1 => windows.push(window(0x203, 1, 1, 15)),
                    2 => windows.push(window(0x203, 1, 2, 15)),
                    _ => windows.push(window(0x203, 1, 1, 19)),
                }
                let mapped = image.map_storage(&windows, &p).unwrap();
                let result = match mapped.verify_guarded(entry, &[reg(0), reg(1)], &inputs) {
                    Ok(_) => vec![0],
                    Err(MappedError::Image(ImageError::Memory(Violation::Operand {
                        input: 0,
                        operand,
                        ..
                    }))) => vec![1, operand as u32],
                    Err(MappedError::Unmapped {
                        input: 0,
                        operand: 1,
                        address,
                    }) => vec![2, address],
                    Err(MappedError::Alias {
                        input: 0,
                        operand: 1,
                        address,
                        alias,
                        target: StorageTarget::Image(ImagePart::Instruction(1)),
                    }) => vec![3, address, alias],
                    Err(e) => panic!("unexpected swap error {e:?}"),
                };
                rows.check("guardedImage", &[source, rights, tail], result);
            }
        }
    }
}
