// The 80386 permits up to 15 bytes. Vary the source and the entire guarded
// destination independently. One symbolic observation covers each lane,
// without using the implementation's slice operation to build an expected
// buffer or requiring any CPU encoder to supply the reference.
use super::{EncodeIntoError, copy};

#[kani::proof]
#[kani::unwind(18)]
fn complete_or_untouched() {
    let source: [u8; 15] = kani::any();
    let original: [u8; 18] = kani::any();
    let width = usize::from(kani::any::<u8>() % 15) + 1;
    let available = usize::from(kani::any::<u8>() % 17);
    let index = usize::from(kani::any::<u8>() % 18);
    let mut actual = original;
    let result = copy::<()>(&source[..width], &mut actual[1..1 + available]);
    if available >= width {
        assert_eq!(result.unwrap().get(), width);
    } else {
        assert_eq!(
            result,
            Err(EncodeIntoError::BufferTooSmall {
                needed: width,
                available
            })
        );
    }
    let observed = if width <= available && index > 0 && index <= width {
        source[index - 1]
    } else {
        original[index]
    };
    assert_eq!(actual[index], observed);
}
