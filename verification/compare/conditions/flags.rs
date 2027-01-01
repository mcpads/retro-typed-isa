//! A set bit in the truth table represents one P,N,Z,C,V input where
//! the decoded name is true. Single-bit predicates use the low axis.
use super::Rows;
#[path = "../../predicates/inputs.rs"]
mod requirements;
pub(super) use requirements::{jp_flag, reads};

pub(super) const V: u32 = 0xaaaa_aaaa;
pub(super) const C: u32 = 0xcccc_cccc;
pub(super) const Z: u32 = 0xf0f0_f0f0;
pub(super) const N: u32 = 0xff00_ff00;
pub(super) const P: u32 = 0xffff_0000;

#[derive(Clone, Copy, Debug)]
pub(super) struct Expected {
    pub truth: u32,
    pub inputs: u32,
}

impl Expected {
    pub fn read(rows: &mut Rows, tag: &'static str, field: u8) -> Self {
        let [truth, inputs] = rows.expected(tag, &[field.into()]).try_into().unwrap();
        let i = usize::from(field);
        let required = match tag {
            "rel8" => requirements::MOS[i >> 6],
            "jp" => requirements::ZILOG[i >> 1],
            "arm-branch" => requirements::ARM[i >> 1],
            "jcc" => requirements::X86[i >> 1],
            "scc" => requirements::SCC[i >> 1],
            "bcond" => requirements::V810[i & 7],
            "tlcs" => requirements::TLCS[i & 7],
            "superh" => 1,
            "power" => u32::from(field & 16 == 0) | (u32::from(field & 4 == 0) << 1),
            _ => panic!("unknown condition family {tag}"),
        };
        assert_eq!(required, inputs, "required inputs for {tag} {field}");
        Self { truth, inputs }
    }

    #[track_caller]
    pub fn check(self, profile: &str, actual: u32, inputs: u32) {
        assert_eq!(actual, self.truth, "{profile} condition polarity");
        assert_eq!(inputs, self.inputs, "{profile} condition inputs");
    }
}
