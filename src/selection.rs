use crate::model::Utxo;
use std::fmt;

#[derive(Debug, PartialEq)]
pub enum SelectError {
    InsufficientFunds { available: u64, needed: u64 },
    Overflow,
}

impl fmt::Display for SelectError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            SelectError::InsufficientFunds { available, needed } => write!(
                f,
                "insufficient funds: have {} sats, need {} sats",
                available, needed
            ),
            SelectError::Overflow => write!(f, "amounts are too large (integer overflow)"),
        }
    }
}

#[derive(Debug)]
pub struct Selection {
    pub selected: Vec<Utxo>,
    pub total: u64,
}

/// Take coins in the given order until their total reaches `target`.
fn take_until(ordered: Vec<&Utxo>, target: u64) -> Result<Selection, SelectError> {
    let mut selected = Vec::new();
    let mut total: u64 = 0;

    for u in ordered {
        if total >= target {
            break;
        }
        total = total.checked_add(u.value).ok_or(SelectError::Overflow)?;
        selected.push(u.clone());
    }

    if total >= target {
        Ok(Selection { selected, total })
    } else {
        Err(SelectError::InsufficientFunds {
            available: total,
            needed: target,
        })
    }
}

pub fn largest_first(utxos: &[Utxo], target: u64) -> Result<Selection, SelectError> {
    let mut sorted: Vec<&Utxo> = utxos.iter().collect();
    sorted.sort_by(|a, b| {
        b.value
            .cmp(&a.value)
            .then_with(|| a.txid.cmp(&b.txid))
            .then_with(|| a.vout.cmp(&b.vout))
    });
    take_until(sorted, target)
}

pub fn smallest_first(utxos: &[Utxo], target: u64) -> Result<Selection, SelectError> {
    let mut sorted: Vec<&Utxo> = utxos.iter().collect();
    sorted.sort_by(|a, b| {
        a.value
            .cmp(&b.value)
            .then_with(|| a.txid.cmp(&b.txid))
            .then_with(|| a.vout.cmp(&b.vout))
    });
    take_until(sorted, target)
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

    fn sample() -> Vec<Utxo> {
        vec![
            coin("aa", 0, 10_000),
            coin("bb", 0, 50_000),
            coin("cc", 0, 100_000),
            coin("dd", 0, 20_000),
        ]
    }

    #[test]
    fn largest_first_uses_fewest_coins() {
        let sel = largest_first(&sample(), 60_000).unwrap();
        assert_eq!(sel.selected.len(), 1);
        assert_eq!(sel.total, 100_000);
    }

    #[test]
    fn smallest_first_uses_small_coins_first() {
        let sel = smallest_first(&sample(), 60_000).unwrap();
        let values: Vec<u64> = sel.selected.iter().map(|u| u.value).collect();
        assert_eq!(values, vec![10_000, 20_000, 50_000]);
        assert_eq!(sel.total, 80_000);
    }

    #[test]
    fn exact_match_stops_immediately() {
        let sel = largest_first(&sample(), 100_000).unwrap();
        assert_eq!(sel.selected.len(), 1);
        assert_eq!(sel.total, 100_000);
    }

    #[test]
    fn insufficient_funds_reports_amounts() {
        assert_eq!(
            largest_first(&sample(), 500_000).err(),
            Some(SelectError::InsufficientFunds {
                available: 180_000,
                needed: 500_000
            })
        );
    }

    #[test]
    fn no_coins_is_insufficient() {
        assert_eq!(
            largest_first(&[], 1).err(),
            Some(SelectError::InsufficientFunds {
                available: 0,
                needed: 1
            })
        );
    }

    #[test]
    fn overflow_is_an_error_not_a_wraparound() {
        let coins = vec![coin("aa", 0, u64::MAX), coin("bb", 0, 1)];
        assert_eq!(
            smallest_first(&coins, u64::MAX).err(),
            Some(SelectError::Overflow)
        );
    }

    #[test]
    fn ties_are_broken_deterministically() {
        let coins = vec![
            coin("bb", 0, 5_000),
            coin("aa", 1, 5_000),
            coin("aa", 0, 5_000),
        ];
        let sel = largest_first(&coins, 15_000).unwrap();
        let order: Vec<(String, u32)> = sel
            .selected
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
}
