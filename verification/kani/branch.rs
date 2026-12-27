//! Symbolic checks of the CPU paths behind the address cases.
mod arm;
mod mips;
mod short_pc;
mod slot;
mod superh;

fn signed(raw: u32, bits: u32) -> i64 {
    let modulus = 1i64 << bits;
    let x = i64::from(raw);
    if x < modulus / 2 { x } else { x - modulus }
}
