use crate::fees::{self, FeeError};
use crate::model::{OutputKind, Payment, Utxo};
use std::fmt;

#[derive(Debug, PartialEq)]
pub enum SelectError {
    InsufficientFunds { available: u64, needed: u64 },
    Overflow,
    Fee(FeeError),
}

impl From<FeeError> for SelectError {
    fn from(e: FeeError) -> Self {
        SelectError::Fee(e)
    }
}

impl fmt::Display for SelectError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SelectError::InsufficientFunds { available, needed } => write!(
                f,
                "insufficient funds: have {} sats, need {} sats (payments plus fee)",
                available, needed
            ),
            SelectError::Overflow => write!(f, "amounts are too large (integer overflow)"),
            SelectError::Fee(e) => write!(f, "{}", e),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Strategy {
    LargestFirst,
    SmallestFirst,
}

impl Strategy {
    pub fn name(&self) -> &'static str {
        match self {
            Strategy::LargestFirst => "largest-first",
            Strategy::SmallestFirst => "smallest-first",
        }
    }
}

/// The order in which a strategy looks at the coins.
/// Ties are broken by txid and vout so the result is always the same.
pub fn ordered(utxos: &[Utxo], strategy: Strategy) -> Vec<&Utxo> {
    let mut sorted: Vec<&Utxo> = utxos.iter().collect();
    sorted.sort_by(|a, b| {
        let by_value = match strategy {
            Strategy::LargestFirst => b.value.cmp(&a.value),
            Strategy::SmallestFirst => a.value.cmp(&b.value),
        };
        by_value
            .then_with(|| a.txid.cmp(&b.txid))
            .then_with(|| a.vout.cmp(&b.vout))
    });
    sorted
}

#[derive(Debug)]
pub struct FundedSelection {
    pub selected: Vec<Utxo>,
    pub total_in: u64,
    pub weight: u64,
    pub fee: u64,
    pub excess: u64, // total_in - payments - fee
}

/// Add coins one at a time, in the strategy's order. After each coin, estimate
/// the fee for the transaction as it would look now, and stop as soon as the
/// coins cover the payments plus that fee.
pub fn select_with_fee(
    utxos: &[Utxo],
    payments: &[Payment],
    fee_rate: f64,
    strategy: Strategy,
) -> Result<FundedSelection, SelectError> {
    let rate_milli = fees::fee_rate_to_milli(fee_rate)?;

    let mut pay: u64 = 0;
    for p in payments {
        pay = pay.checked_add(p.value).ok_or(SelectError::Overflow)?;
    }

    let out_kinds: Vec<OutputKind> = payments.iter().map(|p| p.kind).collect();

    let mut selected: Vec<Utxo> = Vec::new();
    let mut in_kinds = Vec::new();
    let mut total: u64 = 0;

    // What we need even before choosing any coin (used if there are no coins).
    let weight = fees::estimate_weight(&in_kinds, &out_kinds);
    let mut needed = pay
        .checked_add(fees::fee_for_weight(rate_milli, weight)?)
        .ok_or(SelectError::Overflow)?;

    for u in ordered(utxos, strategy) {
        total = total.checked_add(u.value).ok_or(SelectError::Overflow)?;
        selected.push(u.clone());
        in_kinds.push(u.kind);

        let weight = fees::estimate_weight(&in_kinds, &out_kinds);
        let fee = fees::fee_for_weight(rate_milli, weight)?;
        needed = pay.checked_add(fee).ok_or(SelectError::Overflow)?;

        if total >= needed {
            return Ok(FundedSelection {
                selected,
                total_in: total,
                weight,
                fee,
                excess: total - needed,
            });
        }
    }

    Err(SelectError::InsufficientFunds {
        available: total,
        needed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::InputKind;

    fn coin(txid: &str, vout: u32, value: u64) -> Utxo {
        Utxo {
            txid: txid.to_string(),
            vout,
            value,
            kind: InputKind::P2wpkh,
        }
    }

    fn pay(value: u64) -> Payment {
        Payment {
            address: "addr".to_string(),
            value,
            kind: OutputKind::P2wpkh,
        }
    }

    #[test]
    fn largest_first_order() {
        let coins = vec![
            coin("aa", 0, 10_000),
            coin("bb", 0, 100_000),
            coin("cc", 0, 50_000),
        ];
        let values: Vec<u64> = ordered(&coins, Strategy::LargestFirst)
            .iter()
            .map(|u| u.value)
            .collect();
        assert_eq!(values, vec![100_000, 50_000, 10_000]);
    }

    #[test]
    fn smallest_first_order() {
        let coins = vec![
            coin("aa", 0, 10_000),
            coin("bb", 0, 100_000),
            coin("cc", 0, 50_000),
        ];
        let values: Vec<u64> = ordered(&coins, Strategy::SmallestFirst)
            .iter()
            .map(|u| u.value)
            .collect();
        assert_eq!(values, vec![10_000, 50_000, 100_000]);
    }

    #[test]
    fn ties_are_broken_deterministically() {
        let coins = vec![
            coin("bb", 0, 5_000),
            coin("aa", 1, 5_000),
            coin("aa", 0, 5_000),
        ];
        let order: Vec<(String, u32)> = ordered(&coins, Strategy::LargestFirst)
            .iter()
            .map(|u| (u.txid.clone(), u.vout))
            .collect();
        assert_eq!(
            order,
            vec![
                ("aa".to_string(), 0),
                ("aa".to_string(), 1),
                ("bb".to_string(), 0)
            ]
        );
    }

    #[test]
    fn one_big_coin_covers_payment_and_fee() {
        // 1 P2WPKH input, 1 P2WPKH output = 110 vB, so 220 sats at 2 sat/vB
        let coins = vec![coin("aa", 0, 100_000), coin("bb", 0, 10_000)];
        let f = select_with_fee(&coins, &[pay(60_000)], 2.0, Strategy::LargestFirst).unwrap();
        assert_eq!(f.selected.len(), 1);
        assert_eq!(f.total_in, 100_000);
        assert_eq!(f.weight, 438);
        assert_eq!(f.fee, 220);
        assert_eq!(f.excess, 100_000 - 60_000 - 220);
    }

    #[test]
    fn fee_can_force_an_extra_coin() {
        // The first coin covers the payment but not the fee, so a second is needed.
        let coins = vec![coin("aa", 0, 60_100), coin("bb", 0, 50_000)];
        let f = select_with_fee(&coins, &[pay(60_000)], 2.0, Strategy::LargestFirst).unwrap();
        assert_eq!(f.selected.len(), 2);
        // 2 P2WPKH inputs + 1 P2WPKH output = 710 WU = 178 vB, so 356 sats
        assert_eq!(f.weight, 710);
        assert_eq!(f.fee, 356);
        assert_eq!(f.excess, 110_100 - 60_000 - 356);
    }

    #[test]
    fn exact_amount_with_fee_has_no_excess() {
        // 60_000 + 220 exactly
        let coins = vec![coin("aa", 0, 60_220)];
        let f = select_with_fee(&coins, &[pay(60_000)], 2.0, Strategy::LargestFirst).unwrap();
        assert_eq!(f.excess, 0);
    }

    #[test]
    fn one_sat_short_is_insufficient() {
        let coins = vec![coin("aa", 0, 60_219)];
        assert_eq!(
            select_with_fee(&coins, &[pay(60_000)], 2.0, Strategy::LargestFirst).err(),
            Some(SelectError::InsufficientFunds {
                available: 60_219,
                needed: 60_220
            })
        );
    }

    #[test]
    fn no_coins_reports_what_is_needed() {
        // no inputs, so no SegWit marker: 40 + 124 = 164 WU = 41 vB, so 82 sats at 2 sat/vB
        assert_eq!(
            select_with_fee(&[], &[pay(1_000)], 2.0, Strategy::LargestFirst).err(),
            Some(SelectError::InsufficientFunds {
                available: 0,
                needed: 1_000 + 82
            })
        );
    }

    #[test]
    fn higher_fee_rate_needs_more_money() {
        let coins = vec![coin("aa", 0, 60_500)];
        assert!(select_with_fee(&coins, &[pay(60_000)], 2.0, Strategy::LargestFirst).is_ok());
        assert!(select_with_fee(&coins, &[pay(60_000)], 10.0, Strategy::LargestFirst).is_err());
    }

    #[test]
    fn invalid_fee_rate_is_an_error() {
        let coins = vec![coin("aa", 0, 100_000)];
        assert_eq!(
            select_with_fee(&coins, &[pay(1_000)], 0.0, Strategy::LargestFirst).err(),
            Some(SelectError::Fee(FeeError::InvalidFeeRate))
        );
    }

    #[test]
    fn overflowing_payments_are_an_error() {
        let coins = vec![coin("aa", 0, 100_000)];
        assert_eq!(
            select_with_fee(
                &coins,
                &[pay(u64::MAX), pay(1)],
                2.0,
                Strategy::LargestFirst
            )
            .err(),
            Some(SelectError::Overflow)
        );
    }

    #[test]
    fn overflowing_coin_total_is_an_error() {
        let coins = vec![coin("aa", 0, u64::MAX), coin("bb", 0, 1)];
        assert_eq!(
            select_with_fee(&coins, &[pay(u64::MAX - 1)], 2.0, Strategy::SmallestFirst).err(),
            Some(SelectError::Overflow)
        );
    }
}
