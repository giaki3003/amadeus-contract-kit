use amadeus_exec::Orchestrator;
use amadeus_types::{vser, Pk, TxContext};
use amadeus_wasm_abi::host_helpers as helpers;
use rocksv10::{Cf, DB};

fn enc_list(vals: &[vser::V]) -> Vec<u8> {
    let mut b = Vec::new();
    vser::enc_list(&mut b, vals);
    b
}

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

fn reserves_of(db: &DB, amm: &Pk) -> (u128, u128) {
    let key = helpers::ns_key_for(&amm.0, b"amm", b"reserves");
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

#[test]
fn amm_sequential_calls_consistent() {
    let db = DB::open_in_memory();
    let signer = Pk([0x11; 48]);
    let amm = Pk([0xAA; 48]);
    let a = Pk([0xA1; 48]);
    let orch = Orchestrator::new_with_limit(50_000_000);

    // Seed signer balances (AMA/TKN)
    {
        let mut t = db.txn();
        let k_ama = amadeus_types::keys::coin_balance_key_for(&signer, "AMA");
        let k_tkn = amadeus_types::keys::coin_balance_key_for(&signer, "TKN");
        t.put(
            Cf::ContractState,
            &k_ama,
            &amadeus_types::ascii_amount::encode(10_000_000_000),
        );
        t.put(
            Cf::ContractState,
            &k_tkn,
            &amadeus_types::ascii_amount::encode(20_000_000_000),
        );
        let _ = t.commit();
    }

    // Deploy AMM and init("TKN") under account amm
    let wasm_amm = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target/wasm32-unknown-unknown/release/amm_pair.wasm"),
    )
    .ok()
    .or_else(|| {
        let _ = std::process::Command::new("cargo")
            .args([
                "build",
                "-p",
                "amm-pair",
                "--target",
                "wasm32-unknown-unknown",
                "--release",
            ])
            .status();
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap()
                .join("target/wasm32-unknown-unknown/release/amm_pair.wasm"),
        )
        .ok()
    })
    .expect("build/load amm wasm");
    {
        let mut t = db.txn();
        amadeus_bic::contract::deploy(&mut t, &amm, &wasm_amm).unwrap();
        let _ = t.commit();
    }
    let _ = orch
        .apply(
            &db,
            ctx(signer, amm),
            &wasm_amm,
            "init",
            &enc_list(&[vser::V::Bytes(b"TKN".to_vec())]),
        )
        .unwrap();

    // Load A wasm and call amm_add_twice(amm, ama1,b1, ama2,b2)
    let wasm_a = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap()
            .join("target/wasm32-unknown-unknown/release/test_contract_a.wasm"),
    )
    .ok()
    .or_else(|| {
        let _ = std::process::Command::new("cargo")
            .args([
                "build",
                "-p",
                "test-contract-a",
                "--target",
                "wasm32-unknown-unknown",
                "--release",
            ])
            .status();
        std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .ancestors()
                .nth(2)
                .unwrap()
                .join("target/wasm32-unknown-unknown/release/test_contract_a.wasm"),
        )
        .ok()
    })
    .expect("build/load a wasm");

    let ama1 = 1_000_000u128;
    let b1 = 2_000_000u128;
    let ama2 = 3_000_000u128;
    let b2 = 6_000_000u128;
    let args = enc_list(&[
        vser::V::Bytes(amm.0.to_vec()),
        vser::V::Int(ama1 as i128),
        vser::V::Int(b1 as i128),
        vser::V::Int(ama2 as i128),
        vser::V::Int(b2 as i128),
    ]);
    let _ = orch
        .apply(&db, ctx(signer, a), &wasm_a, "amm_add_twice", &args)
        .expect("call ok");

    // Check AMM reserves equal sum of inputs; sequential calls within one tx kept state consistent.
    let (ra, rb) = reserves_of(&db, &amm);
    assert_eq!(ra, ama1 + ama2);
    assert_eq!(rb, b1 + b2);
}
