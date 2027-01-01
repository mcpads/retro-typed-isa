//! Symbolic checks for the consumer algorithms, kept out of ordinary builds.
#[cfg(any(
    feature = "m68000-core",
    feature = "z80-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "w65c816"
))]
mod conditions;
mod flow;
mod lanes;
mod operands;
mod registers;
