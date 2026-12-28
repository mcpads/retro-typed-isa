//! Toshiba CPU900H §3.2.5 and pp. 45–46. Register starts per width.
//! The DMAM column is one byte wide. The next column is crossed out.
use tlcs900h::OperandSize::{self, Byte, Long, Word};
pub(crate) fn control(size: OperandSize, c: u8) -> bool {
    match size {
        Byte => matches!(c, 0..=0x22 | 0x24..=0x26 | 0x28..=0x2a | 0x2c..=0x2e | 0x3c | 0x3d),
        Word => matches!(c, 0x00..=0x1e | 0x20 | 0x24 | 0x28 | 0x2c | 0x3c) && c & 1 == 0,
        Long => matches!(c, 0x00 | 0x04 | 0x08 | 0x0c | 0x10 | 0x14 | 0x18 | 0x1c),
    }
}
