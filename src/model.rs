use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InputKind {
    P2pkh,
    P2shP2wpkh,
    P2wpkh,
    P2tr,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputKind {
    P2pkh,
    P2sh,
    #[default]
    P2wpkh,
    P2wsh,
    P2tr,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Utxo {
    pub txid: String,
    pub vout: u32,
    pub value: u64, // in satoshis
    pub kind: InputKind,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Payment {
    pub address: String,
    pub value: u64, // in satoshis
    #[serde(default)]
    pub kind: OutputKind, // used for fee estimation; defaults to p2wpkh
}

#[derive(Debug, Deserialize)]
pub struct Request {
    pub utxos: Vec<Utxo>,
    pub payments: Vec<Payment>,
    pub change_address: String,
    pub fee_rate: f64, // sat/vB
}

pub fn load_request(path: &str) -> Result<Request, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {}", path, e))?;
    serde_json::from_str(&text).map_err(|e| format!("invalid request file: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_request() {
        let json = r#"{
            "utxos": [
                {"txid": "aa", "vout": 1, "value": 100000, "kind": "p2sh-p2wpkh"},
                {"txid": "bb", "vout": 0, "value": 50000, "kind": "p2tr"}
            ],
            "payments": [{"address": "bcrt1qexample", "value": 60000}],
            "change_address": "bcrt1qchange",
            "fee_rate": 2.5
        }"#;
        let req: Request = serde_json::from_str(json).unwrap();
        assert_eq!(req.utxos.len(), 2);
        assert_eq!(req.utxos[0].kind, InputKind::P2shP2wpkh);
        assert_eq!(req.utxos[1].kind, InputKind::P2tr);
        assert_eq!(req.payments[0].value, 60_000);
        assert_eq!(req.fee_rate, 2.5);
    }

    #[test]
    fn rejects_unknown_input_kind() {
        let json = r#"{"txid":"aa","vout":0,"value":1,"kind":"p2xyz"}"#;
        assert!(serde_json::from_str::<Utxo>(json).is_err());
    }

    #[test]
    fn payment_kind_defaults_to_p2wpkh() {
        let json = r#"{"address": "x", "value": 1}"#;
        let p: Payment = serde_json::from_str(json).unwrap();
        assert_eq!(p.kind, OutputKind::P2wpkh);
    }

    #[test]
    fn payment_kind_can_be_set() {
        let json = r#"{"address": "x", "value": 1, "kind": "p2tr"}"#;
        let p: Payment = serde_json::from_str(json).unwrap();
        assert_eq!(p.kind, OutputKind::P2tr);
    }
}
