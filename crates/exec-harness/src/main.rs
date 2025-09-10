use amadeus_exec::{mutations_hash, Orchestrator};
use amadeus_types::{ascii_amount, keys, vser};
use amadeus_types::{Pk, TxContext};
use rocksv10::{Cf, DB};
use std::fs;

fn seed_balance(db: &DB, pk: &Pk, symbol: &str, amount: u128) {
    let mut t = db.txn();
    let k = keys::coin_balance_key_for(pk, symbol);
    t.put(Cf::ContractState, &k, &ascii_amount::encode(amount));
    let _ = t.commit();
}

fn enc_list(vals: &[vser::V]) -> Vec<u8> {
    let mut b = Vec::new();
    vser::enc_list(&mut b, vals);
    b
}

fn dec_int_list(bytes: &[u8]) -> Vec<i128> {
    if let Some((vser::V::List(xs), _)) = vser::dec(bytes) {
        xs.into_iter()
            .map(|v| if let vser::V::Int(n) = v { n } else { 0 })
            .collect()
    } else {
        Vec::new()
    }
}

fn main() {
    // Args: <wasm_path> (optional)
    let wasm_path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/wasm32-unknown-unknown/release/amm_pair.wasm".to_string());
    let code = fs::read(&wasm_path).expect("read wasm");

    let db = DB::open_in_memory();
    let signer = Pk([0x11u8; 48]);
    let selfpk = Pk([0x22u8; 48]);
    // Seed balances for signer
    seed_balance(&db, &signer, "AMA", 1_000_000_000_000);
    seed_balance(&db, &signer, "TKN", 1_000_000_000_000);

    let ctx = |attached: Option<(&str, u128)>| -> TxContext {
        TxContext {
            epoch: 1,
            height: 1,
            tx_hash: [0u8; 32],
            signer,
            origin: signer,
            self_pk: selfpk,
            caller: signer,
            attached_symbol: attached.map(|(s, _)| amadeus_types::Symbol(s.to_string())),
            attached_amount: attached.map(|(_, a)| a),
            entry_prev_hash: [0u8; 32],
            entry_slot: 0,
            entry_prev_slot: 0,
            entry_signer: signer,
            entry_vr: Vec::new(),
            entry_vr_b3: [0u8; 32],
            entry_dr: Vec::new(),
            tx_index: 0,
            tx_nonce: None,
            readonly: false,
            seed: None,
            seedf64: 1.0,
            call_counter: 0,
            call_exec_points: 0,
            call_exec_points_remaining: 0,
        }
    };

    let fuel_limit = std::env::var("FUEL")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(50_000_000);
    let orch = Orchestrator::new_with_limit(fuel_limit);

    // init("TKN")
    {
        let args = enc_list(&[vser::V::Bytes(b"TKN".to_vec())]);
        let (out, muts) = orch
            .apply(&db, ctx(None), &code, "init", &args)
            .expect("init ok");
        println!(
            "init: ret={} gas_used={} muts={} hash={:x?}",
            out.ret.len(),
            out.gas_used,
            muts.len(),
            mutations_hash(&muts)
        );
    }

    // add_liquidity(1e9, 2e9)
    let minted = {
        let args = enc_list(&[vser::V::Int(1_000_000_000), vser::V::Int(2_000_000_000)]);
        let (out, muts) = orch
            .apply(&db, ctx(None), &code, "add_liquidity", &args)
            .expect("add_liquidity ok");
        let ints = dec_int_list(&out.ret);
        let minted = ints.first().copied().unwrap_or(0);
        println!(
            "add_liquidity: minted={} gas_used={} muts={} hash={:x?}",
            minted,
            out.gas_used,
            muts.len(),
            mutations_hash(&muts)
        );
        minted as u128
    };

    // Capture K before swap
    let k_before = {
        let key = {
            let mut k = Vec::new();
            k.extend_from_slice(b"wasm:");
            k.extend_from_slice(&selfpk.0);
            k.extend_from_slice(b":amm:reserves");
            k
        };
        let t = db.txn();
        let bytes = t.get(Cf::ContractState, &key).unwrap_or_default();
        let (ra, rb) = if bytes.len() >= 32 {
            let mut a = [0u8; 16];
            let mut b = [0u8; 16];
            a.copy_from_slice(&bytes[..16]);
            b.copy_from_slice(&bytes[16..32]);
            (u128::from_le_bytes(a), u128::from_le_bytes(b))
        } else {
            (0, 0)
        };
        ra.saturating_mul(rb)
    };

    // swap_exact_in(1e7, "AMA→TKN") and assert K increases
    let k_after_swap = {
        let args = enc_list(&[
            vser::V::Int(10_000_000),
            vser::V::Bytes("AMA→TKN".as_bytes().to_vec()),
        ]);
        let (out, muts) = orch
            .apply(&db, ctx(None), &code, "swap_exact_in", &args)
            .expect("swap ok");
        let ints = dec_int_list(&out.ret);
        let out_amt = ints.first().copied().unwrap_or(0);
        println!(
            "swap AMA→TKN: out={} gas_used={} muts={} hash={:x?}",
            out_amt,
            out.gas_used,
            muts.len(),
            mutations_hash(&muts)
        );
        // read K now
        let key = {
            let mut k = Vec::new();
            k.extend_from_slice(b"wasm:");
            k.extend_from_slice(&selfpk.0);
            k.extend_from_slice(b":amm:reserves");
            k
        };
        let t = db.txn();
        let bytes = t.get(Cf::ContractState, &key).unwrap_or_default();
        let (ra, rb) = if bytes.len() >= 32 {
            let mut a = [0u8; 16];
            let mut b = [0u8; 16];
            a.copy_from_slice(&bytes[..16]);
            b.copy_from_slice(&bytes[16..32]);
            (u128::from_le_bytes(a), u128::from_le_bytes(b))
        } else {
            (0, 0)
        };
        ra.saturating_mul(rb)
    };
    assert!(
        k_after_swap >= k_before,
        "K did not increase after swap: before={} after={}",
        k_before,
        k_after_swap
    );

    // remove_liquidity(minted/2)
    {
        let args = enc_list(&[vser::V::Int((minted / 2) as i128)]);
        let (out, muts) = orch
            .apply(&db, ctx(None), &code, "remove_liquidity", &args)
            .expect("remove ok");
        let ints = dec_int_list(&out.ret);
        let out_ama = ints.first().copied().unwrap_or(0);
        let out_b = ints.get(1).copied().unwrap_or(0);
        println!(
            "remove_liquidity: out_ama={} out_b={} gas_used={} muts={} hash={:x?}",
            out_ama,
            out_b,
            out.gas_used,
            muts.len(),
            mutations_hash(&muts)
        );
    }

    // Print reserves after remove_liquidity (K may drop due to liquidity burn)
    {
        let key = {
            let mut k = Vec::new();
            k.extend_from_slice(b"wasm:");
            k.extend_from_slice(&selfpk.0);
            k.extend_from_slice(b":amm:reserves");
            k
        };
        let t = db.txn();
        let bytes = t.get(Cf::ContractState, &key).unwrap_or_default();
        let (ra, rb) = if bytes.len() >= 32 {
            let mut a = [0u8; 16];
            let mut b = [0u8; 16];
            a.copy_from_slice(&bytes[..16]);
            b.copy_from_slice(&bytes[16..32]);
            (u128::from_le_bytes(a), u128::from_le_bytes(b))
        } else {
            (0, 0)
        };
        println!("final reserves: AMA={} TKN={}", ra, rb);
    }
}
