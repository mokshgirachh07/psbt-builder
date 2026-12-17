mod model;

use std::env;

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

    let available: u64 = req.utxos.iter().map(|u| u.value).sum();
    let to_pay: u64 = req.payments.iter().map(|p| p.value).sum();

    println!("Coins available: {} ({} sats)", req.utxos.len(), available);
    for (i, u) in req.utxos.iter().enumerate() {
        println!(
            "  [{}] {}:{}  {} sats  {:?}",
            i, u.txid, u.vout, u.value, u.kind
        );
    }
    println!("Payments: {} ({} sats)", req.payments.len(), to_pay);
    for (i, p) in req.payments.iter().enumerate() {
        println!("  [{}] {}  {} sats", i, p.address, p.value);
    }
    println!("Change address: {}", req.change_address);
    println!("Fee rate: {} sat/vB", req.fee_rate);
}
