mod fees;
mod model;
mod selection;

use selection::Strategy;
use std::env;

/// Sum for display only. `saturating_add` stops at u64::MAX instead of
/// overflowing. The real money checks use `checked_add` and report errors.
fn display_sum(values: impl Iterator<Item = u64>) -> u64 {
    values.fold(0u64, |acc, v| acc.saturating_add(v))
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: psbt-builder <request.json>");
        std::process::exit(1);
    }

    let req = match model::load_request(&args[1]) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("Error: {}", e);
            std::process::exit(1);
        }
    };

    let available = display_sum(req.utxos.iter().map(|u| u.value));
    let to_pay = display_sum(req.payments.iter().map(|p| p.value));

    println!("Coins available: {} ({} sats)", req.utxos.len(), available);
    for (i, u) in req.utxos.iter().enumerate() {
        println!(
            "  [{}] {}:{}  {} sats  {:?}",
            i, u.txid, u.vout, u.value, u.kind
        );
    }
    println!("Payments: {} ({} sats)", req.payments.len(), to_pay);
    for (i, p) in req.payments.iter().enumerate() {
        println!("  [{}] {}  {} sats  {:?}", i, p.address, p.value, p.kind);
    }
    println!("Change address: {}", req.change_address);
    println!("Fee rate: {} sat/vB", req.fee_rate);

    println!();
    println!("Funding {} sats at {} sat/vB:", to_pay, req.fee_rate);
    for strategy in [Strategy::LargestFirst, Strategy::SmallestFirst] {
        match selection::select_with_fee(&req.utxos, &req.payments, req.fee_rate, strategy) {
            Ok(f) => {
                println!(
                    "  {}: {} coins, {} sats in",
                    strategy.name(),
                    f.selected.len(),
                    f.total_in
                );
                println!(
                    "      estimated size {} vB ({} WU), fee {} sats",
                    f.weight.div_ceil(4),
                    f.weight,
                    f.fee
                );
                println!("      left over after payments and fee: {} sats", f.excess);
                for u in &f.selected {
                    println!("      {}:{}  {} sats", u.txid, u.vout, u.value);
                }
            }
            Err(e) => println!("  {}: {}", strategy.name(), e),
        }
    }
}
