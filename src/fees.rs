use crate::model::{InputKind, OutputKind};
use std::fmt;

#[derive(Debug, PartialEq)]
pub enum FeeError {
    InvalidFeeRate,
    Overflow,
}

impl fmt::Display for FeeError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FeeError::InvalidFeeRate => write!(
                f,
                "fee rate must be a positive number (at least 0.001 sat/vB)"
            ),
            FeeError::Overflow => write!(f, "fee calculation overflowed"),
        }
    }
}

pub fn fee_rate_to_milli(rate: f64) -> Result<u64, FeeError> {
    if !rate.is_finite() || rate <= 0.0 {
        return Err(FeeError::InvalidFeeRate);
    }
    let milli = (rate * 1000.0).round();
    if milli < 1.0 {
        return Err(FeeError::InvalidFeeRate);
    }
    if milli >= u64::MAX as f64 {
        return Err(FeeError::Overflow);
    }
    Ok(milli as u64)
}

/// Fee in satoshis for a transaction of the given weight.
/// Nodes compare fee rates using vsize = weight / 4 rounded up, so we do too.
pub fn fee_for_weight(rate_milli: u64, weight: u64) -> Result<u64, FeeError> {
    let vsize = weight.div_ceil(4);
    let milli_sats = rate_milli.checked_mul(vsize).ok_or(FeeError::Overflow)?;
    Ok(milli_sats.div_ceil(1000))
}

// Weights are in weight units (WU): non-witness bytes count 4 each, witness bytes 1 each.
// Input sizes assume the worst case, a 72-byte signature.

pub fn input_weight(kind: InputKind) -> u64 {
    match kind {
        InputKind::P2pkh => 592,      // 148 vB
        InputKind::P2shP2wpkh => 364, // 91 vB
        InputKind::P2wpkh => 272,     // 68 vB
        InputKind::P2tr => 230,       // 57.5 vB (key-path spend)
    }
}

pub fn output_weight(kind: OutputKind) -> u64 {
    match kind {
        OutputKind::P2pkh => 136,  // 34 bytes
        OutputKind::P2sh => 128,   // 32 bytes
        OutputKind::P2wpkh => 124, // 31 bytes
        OutputKind::P2wsh => 172,  // 43 bytes
        OutputKind::P2tr => 172,   // 43 bytes
    }
}

/// How many bytes a varint needs to store `n` (same format as in txparser).
fn varint_len(n: usize) -> u64 {
    if n < 253 {
        1
    } else if n <= 0xffff {
        3
    } else if n <= 0xffff_ffff {
        5
    } else {
        9
    }
}

/// Estimated weight of a transaction with these inputs and outputs.
/// Plain arithmetic is fine here: the numbers are bounded by the number of
/// items in memory times a few hundred, which can never overflow a u64.
pub fn estimate_weight(inputs: &[InputKind], outputs: &[OutputKind]) -> u64 {
    // version (4) + locktime (4) + the two counts, all non-witness bytes
    let mut weight = (4 + 4 + varint_len(inputs.len()) + varint_len(outputs.len())) * 4;

    // SegWit marker and flag: 2 witness-style bytes, only if any input is SegWit
    if inputs.iter().any(|k| *k != InputKind::P2pkh) {
        weight += 2;
    }

    weight += inputs.iter().map(|k| input_weight(*k)).sum::<u64>();
    weight += outputs.iter().map(|k| output_weight(*k)).sum::<u64>();
    weight
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_transaction_sizes() {
        // 1 input, 1 output (vsize is weight / 4, rounded up)
        let w = estimate_weight(&[InputKind::P2wpkh], &[OutputKind::P2wpkh]);
        assert_eq!((w, w.div_ceil(4)), (438, 110));

        // 1 input, 2 outputs: the classic 141 vB native SegWit payment
        let w = estimate_weight(
            &[InputKind::P2wpkh],
            &[OutputKind::P2wpkh, OutputKind::P2wpkh],
        );
        assert_eq!((w, w.div_ceil(4)), (562, 141));

        // legacy: no SegWit marker and flag
        let w = estimate_weight(&[InputKind::P2pkh], &[OutputKind::P2pkh]);
        assert_eq!((w, w.div_ceil(4)), (768, 192));

        // Taproot in and out
        let w = estimate_weight(&[InputKind::P2tr], &[OutputKind::P2tr]);
        assert_eq!((w, w.div_ceil(4)), (444, 111));
    }

    #[test]
    fn many_inputs_use_a_longer_count() {
        let few = estimate_weight(&vec![InputKind::P2wpkh; 252], &[OutputKind::P2wpkh]);
        let many = estimate_weight(&vec![InputKind::P2wpkh; 253], &[OutputKind::P2wpkh]);
        // one more input (272) plus a 3-byte count instead of 1 (+2 bytes = 8 WU)
        assert_eq!(many - few, 272 + 8);
    }

    #[test]
    fn fee_rounds_up() {
        // 2 sat/vB on 110 vB
        assert_eq!(fee_for_weight(2000, 438), Ok(220));
        // 1.5 sat/vB on 110 vB = 165
        assert_eq!(fee_for_weight(1500, 438), Ok(165));
        // 1.001 sat/vB on 110 vB = 110.11, rounded up
        assert_eq!(fee_for_weight(1001, 438), Ok(111));
        // 0.1 sat/vB on 110 vB = 11
        assert_eq!(fee_for_weight(100, 438), Ok(11));
    }

    #[test]
    fn converts_fee_rates() {
        assert_eq!(fee_rate_to_milli(2.0), Ok(2000));
        assert_eq!(fee_rate_to_milli(1.5), Ok(1500));
        assert_eq!(fee_rate_to_milli(0.1), Ok(100));
    }

    #[test]
    fn rejects_bad_fee_rates() {
        assert_eq!(fee_rate_to_milli(0.0), Err(FeeError::InvalidFeeRate));
        assert_eq!(fee_rate_to_milli(-1.0), Err(FeeError::InvalidFeeRate));
        assert_eq!(fee_rate_to_milli(f64::NAN), Err(FeeError::InvalidFeeRate));
        assert_eq!(
            fee_rate_to_milli(f64::INFINITY),
            Err(FeeError::InvalidFeeRate)
        );
        assert_eq!(fee_rate_to_milli(0.0001), Err(FeeError::InvalidFeeRate));
        assert_eq!(fee_rate_to_milli(1e30), Err(FeeError::Overflow));
    }

    #[test]
    fn huge_rate_times_size_overflows_cleanly() {
        assert_eq!(fee_for_weight(u64::MAX, 438), Err(FeeError::Overflow));
    }
}
