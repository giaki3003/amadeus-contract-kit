use amadeus_exec::Orchestrator;
use amadeus_types::{vser, Pk, TxContext};
use amadeus_wasm_abi::host_helpers as helpers;
use rand::Rng;
use rocksv10::{Cf, DB};

fn ctx(signer: Pk, selfpk: Pk) -> TxContext {
    TxContext {
        epoch: 1,
        height: 1,
        tx_hash: [0u8; 32],
        signer,
        origin: signer,
        self_pk: selfpk,
        caller: signer,
        attached_symbol: None,
        attached_amount: None,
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
}

fn reserves_of(db: &DB, selfpk: &Pk) -> (u128, u128) {
    let key = helpers::ns_key_for(&selfpk.0, b"amm", b"reserves");
    let t = db.txn();
    let bytes = t.get(Cf::ContractState, &key).unwrap_or_default();
    if bytes.len() >= 32 {
        let mut a = [0u8; 16];
        let mut b = [0u8; 16];
        a.copy_from_slice(&bytes[..16]);
        b.copy_from_slice(&bytes[16..32]);
        (u128::from_le_bytes(a), u128::from_le_bytes(b))
    } else {
        (0, 0)
    }
}

fn load_wasm() -> Vec<u8> {
    use std::path::PathBuf;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf();
    let wasm_path = root.join("target/wasm32-unknown-unknown/release/amm_pair.wasm");
    if let Ok(bytes) = std::fs::read(&wasm_path) {
        return bytes;
    }
    let status = std::process::Command::new("cargo")
        .args([
            "build",
            "-p",
            "amm-pair",
            "--target",
            "wasm32-unknown-unknown",
            "--release",
        ])
        .status()
        .expect("spawn cargo");
    assert!(status.success(), "build amm-pair wasm");
    std::fs::read(&wasm_path).expect("read wasm")
}

fn enc_list(vals: &[vser::V]) -> Vec<u8> {
    let mut b = Vec::new();
    vser::enc_list(&mut b, vals);
    b
}

#[test]
fn amm_invariants_random_swaps() {
    let code = load_wasm();
    let db = DB::open_in_memory();
    let signer = Pk([0x11u8; 48]);
    let selfpk = Pk([0x22u8; 48]);
    let orch = Orchestrator::new_with_limit(50_000_000);

    // init("TKN")
    {
        let args = enc_list(&[vser::V::Bytes(b"TKN".to_vec())]);
        let _ = orch
            .apply(&db, ctx(signer, selfpk), &code, "init", &args)
            .unwrap();
    }

    // add initial liquidity
    let minted = {
        let args = enc_list(&[vser::V::Int(1_000_000_000), vser::V::Int(2_000_000_000)]);
        let (out, _muts) = orch
            .apply(&db, ctx(signer, selfpk), &code, "add_liquidity", &args)
            .unwrap();
        match vser::dec(&out.ret) {
            Some((vser::V::List(xs), _)) => match xs.first() {
                Some(vser::V::Int(n)) => *n as u128,
                _ => 0,
            },
            _ => 0,
        }
    };

    // record initial reserves
    let (mut r_a, mut r_b) = reserves_of(&db, &selfpk);
    assert!(r_a > 0 && r_b > 0);
    let mut rng = rand::thread_rng();

    // perform random swaps in both directions
    for _ in 0..50 {
        let k_before = r_a.saturating_mul(r_b);
        let dir_ama_to_tkn = rng.gen_bool(0.5);
        let max_in = if dir_ama_to_tkn { r_a / 100 } else { r_b / 100 }; // up to 1% of pool side
        let amount_in = max_in.clamp(1, 50_000);
        let dir_str = if dir_ama_to_tkn {
            "AMA→TKN"
        } else {
            "TKN→AMA"
        };
        let args = enc_list(&[
            vser::V::Int(amount_in as i128),
            vser::V::Bytes(dir_str.as_bytes().to_vec()),
        ]);
        let (_out, _muts) = orch
            .apply(&db, ctx(signer, selfpk), &code, "swap_exact_in", &args)
            .unwrap();
        let (ra2, rb2) = reserves_of(&db, &selfpk);
        // no underflow
        assert!(ra2 <= r_a.saturating_add(amount_in) && rb2 <= r_b.saturating_add(amount_in));
        // K should not decrease (fees make K non-decreasing)
        let k_after = ra2.saturating_mul(rb2);
        assert!(
            k_after >= k_before,
            "K decreased: before={} after={}",
            k_before,
            k_after
        );
        r_a = ra2;
        r_b = rb2;
    }

    // remove half of LP and verify proportional outputs
    {
        let (r_a_before, r_b_before) = reserves_of(&db, &selfpk);
        let lp_total_bytes = {
            let t = db.txn();
            t.get(
                Cf::ContractState,
                &helpers::ns_key_for(&selfpk.0, b"amm", b"lp_total"),
            )
            .unwrap_or_default()
        };
        let lp_total = if lp_total_bytes.len() >= 16 {
            let mut a = [0u8; 16];
            a.copy_from_slice(&lp_total_bytes[..16]);
            u128::from_le_bytes(a)
        } else {
            0
        };
        assert!(lp_total >= minted);
        let remove_amt = minted / 2;
        let args = enc_list(&[vser::V::Int(remove_amt as i128)]);
        let (out, _muts) = orch
            .apply(&db, ctx(signer, selfpk), &code, "remove_liquidity", &args)
            .unwrap();
        let (out_ama, out_b) = match vser::dec(&out.ret) {
            Some((vser::V::List(xs), _)) => {
                let a = if let vser::V::Int(n) = xs[0] {
                    n as u128
                } else {
                    0
                };
                let b = if let vser::V::Int(n) = xs[1] {
                    n as u128
                } else {
                    0
                };
                (a, b)
            }
            _ => (0, 0),
        };
        // expected proportional amounts
        let exp_a = r_a_before.saturating_mul(remove_amt) / lp_total;
        let exp_b = r_b_before.saturating_mul(remove_amt) / lp_total;
        assert_eq!(out_ama, exp_a);
        assert_eq!(out_b, exp_b);
        // reserves drop accordingly
        let (ra2, rb2) = reserves_of(&db, &selfpk);
        assert_eq!(ra2, r_a_before.saturating_sub(out_ama));
        assert_eq!(rb2, r_b_before.saturating_sub(out_b));
    }
}
