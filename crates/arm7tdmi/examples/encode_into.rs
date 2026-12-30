//! Reuse a buffer, then append one checked instruction to a prepared batch.
use arm7tdmi::{Arm7TdmiThumb as Thumb, Register, ThumbInstruction as Op};
use typed_isa_core::{EncodeIntoError, InlineEncode, UnplacedEncode};

fn main() {
    let call = Op::BranchLink { displacement: -6 };
    let ret = Op::BranchExchange {
        source: Register::LINK,
    };
    let mut output = [0xa5; 6];
    let used = Thumb::encode_into(&call, &0x1002, &mut output)
        .unwrap()
        .get();
    assert_eq!(&output[..used], &[0xff, 0xf7, 0xfd, 0xff]);
    assert_eq!(
        Thumb::encode_into(&call, &0x1002, &mut output[used..]),
        Err(EncodeIntoError::BufferTooSmall {
            needed: 4,
            available: 2
        })
    );
    assert_eq!(&output[used..], &[0xa5, 0xa5]);
    Thumb::encode_into(&ret, &0x1006, &mut output[used..]).unwrap();

    let mut batch = Vec::with_capacity(output.len());
    Thumb::with_encoded(&call, &0x1002, |bytes| batch.extend_from_slice(bytes)).unwrap();
    Thumb::with_encoded(&ret, &0x1006, |bytes| batch.extend_from_slice(bytes)).unwrap();
    assert_eq!(batch, output);

    // An unplaced result cannot establish that a call fits at a given PC.
    assert_eq!(Thumb::with_unplaced(&call, |b| b.len()).unwrap(), 4);
    assert!(Thumb::with_encoded(&call, &0xffff_fffe, |_| unreachable!()).is_err());
}
