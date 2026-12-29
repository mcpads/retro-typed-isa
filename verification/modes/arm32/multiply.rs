//! DDI 0100E MUL, MLA, SMLAL, SMULL, UMLAL, UMULL and ARMv5E DSP.
//! Rm is the restricted multiplicand for classic multiply. The DSP
//! extension permits that overlap, but its result pair must be distinct.
use super::*;

#[test]
fn multiply_four_register_fields() {
    for d in 0..16 {
        for a in 0..16 {
            for s in 0..16 {
                for m in 0..16 {
                    let (hi, lo, rm, rs) = (reg(d), reg(a), reg(m), reg(s));
                    let fields = d << 16 | a << 12 | s << 8 | m;
                    let no_pc = d != 15 && a != 15 && s != 15 && m != 15;
                    for (cond, condition) in (0u32..).zip(CONDITIONS) {
                        let base = cond << 28 | 0x90 | fields;
                        for f in 0..4u32 {
                            let accumulate = f & 2 != 0;
                            let set_flags = f & 1 != 0;
                            let word = base | f << 20;
                            both(
                                word,
                                A::Multiply {
                                    condition,
                                    accumulate,
                                    set_flags,
                                    destination: hi,
                                    multiplicand: rm,
                                    multiplier: rs,
                                    addend: lo,
                                },
                                no_pc && d != m && (accumulate || a == 0),
                            );
                            for (bits, signed) in [(0x0080_0000, false), (0x00c0_0000, true)] {
                                both(
                                    word | bits,
                                    A::MultiplyLong {
                                        condition,
                                        signed,
                                        accumulate,
                                        set_flags,
                                        destination_low: lo,
                                        destination_high: hi,
                                        multiplicand: rm,
                                        multiplier: rs,
                                    },
                                    no_pc && d != a && d != m && a != m,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
pub(crate) fn dsp_register_fields_and_halves() {
    use arm946e_s::HalfwordSelection::*;
    for d in 0..16 {
        for a in 0..16 {
            for s in 0..16 {
                for m in 0..16 {
                    let (destination, addend, first, second) = (reg(d), reg(a), reg(m), reg(s));
                    let word = 0xe100_0080 | d << 16 | a << 12 | s << 8 | m;
                    let no_pc = d != 15 && a != 15 && s != 15 && m != 15;
                    for (y, second_half) in [(0, Bottom), (64, Top)] {
                        extension(
                            word | y | 0x0020_0000,
                            B::SignedWordHalfwordMultiplyAccumulate {
                                condition: Always,
                                destination,
                                word: first,
                                halfword: second,
                                half: second_half,
                                addend,
                            },
                            no_pc,
                        );
                        if a == 0 {
                            extension(
                                word | y | 0x0020_0020,
                                B::SignedWordHalfwordMultiply {
                                    condition: Always,
                                    destination,
                                    word: first,
                                    halfword: second,
                                    half: second_half,
                                },
                                no_pc,
                            );
                        } else {
                            reject::<V5>(PC, &(word | y | 0x0020_0020).to_le_bytes());
                        }
                        for (x, first_half) in [(0, Bottom), (32, Top)] {
                            extension(
                                word | x | y,
                                B::SignedHalfwordMultiplyAccumulate {
                                    condition: Always,
                                    destination,
                                    first,
                                    first_half,
                                    second,
                                    second_half,
                                    addend,
                                },
                                no_pc,
                            );
                            extension(
                                word | x | y | 0x0040_0000,
                                B::SignedHalfwordMultiplyAccumulateLong {
                                    condition: Always,
                                    destination_low: addend,
                                    destination_high: destination,
                                    first,
                                    first_half,
                                    second,
                                    second_half,
                                },
                                no_pc && d != a,
                            );
                            if a == 0 {
                                extension(
                                    word | x | y | 0x0060_0000,
                                    B::SignedHalfwordMultiply {
                                        condition: Always,
                                        destination,
                                        first,
                                        first_half,
                                        second,
                                        second_half,
                                    },
                                    no_pc,
                                );
                            } else {
                                reject::<V5>(PC, &(word | x | y | 0x0060_0000).to_le_bytes());
                            }
                        }
                    }
                }
            }
        }
    }
}
