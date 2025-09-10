use amadeus_exec::Orchestrator;
use amadeus_types::{vser, Pk, TxContext};
use amadeus_wasm_abi::host_helpers as helpers;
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

fn load_wasm(crate_name: &str) -> Vec<u8> {
    use std::path::PathBuf;
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf();
    let wasm_path = root.join(format!(
        "target/wasm32-unknown-unknown/release/{}.wasm",
        crate_name.replace('-', "_")
    ));
    if let Ok(bytes) = std::fs::read(&wasm_path) {
        return bytes;
    }
    let status = std::process::Command::new("cargo")
        .args([
            "build",
            "--release",
            "--target",
            "wasm32-unknown-unknown",
            "-p",
            crate_name,
        ])
        .status()
        .expect("spawn cargo");
    assert!(status.success(), "build wasm for {}", crate_name);
    std::fs::read(&wasm_path).expect("read wasm")
}

fn enc_list(vals: &[vser::V]) -> Vec<u8> {
    let mut b = Vec::new();
    vser::enc_list(&mut b, vals);
    b
}

#[test]
fn caller_semantics_and_persist() {
    let db = DB::open_in_memory();
    let pk_a = Pk([0xAA; 48]);
    let pk_b = Pk([0xBB; 48]);
    // Deploy B
    let wasm_b = load_wasm("test-contract-b");
    {
        let mut t = db.txn();
        amadeus_bic::contract::deploy(&mut t, &pk_b, &wasm_b).unwrap();
        let _ = t.commit();
    }
    let wasm_a = load_wasm("test-contract-a");
    let orch = Orchestrator::new_with_limit(1_000_000);
    // A calls B.record_caller
    let args = enc_list(&[vser::V::Bytes(pk_b.0.to_vec())]);
    let (_out, muts) = orch
        .apply(&db, ctx(pk_a, pk_a), &wasm_a, "call_record", &args)
        .expect("call ok");
    assert!(!muts.is_empty());
    // Verify B saw A.self_pk as caller and persisted
    let key = helpers::ns_key_for(&pk_b.0, b"test", b"caller_seen");
    let t = db.txn();
    let seen = t.get(Cf::ContractState, &key).expect("caller_seen");
    assert_eq!(seen, pk_a.0);
}

#[test]
fn trap_rolls_back() {
    let db = DB::open_in_memory();
    let pk_a = Pk([0xAA; 48]);
    let pk_b = Pk([0xBB; 48]);
    let wasm_b = load_wasm("test-contract-b");
    {
        let mut t = db.txn();
        amadeus_bic::contract::deploy(&mut t, &pk_b, &wasm_b).unwrap();
        let _ = t.commit();
    }
    let wasm_a = load_wasm("test-contract-a");
    let orch = Orchestrator::new_with_limit(1_000_000);
    let args = enc_list(&[vser::V::Bytes(pk_b.0.to_vec())]);
    let res = orch.apply(&db, ctx(pk_a, pk_a), &wasm_a, "call_write_then_trap", &args);
    assert!(res.is_err(), "expected trap to error");
    // Ensure B's prewrite did not persist
    let key = helpers::ns_key_for(&pk_b.0, b"test", b"prewrite");
    let t = db.txn();
    assert!(t.get(Cf::ContractState, &key).is_none());
}

#[test]
fn gas_exhaustion_rolls_back() {
    let db = DB::open_in_memory();
    let pk_a = Pk([0xAA; 48]);
    let pk_b = Pk([0xBB; 48]);
    let wasm_b = load_wasm("test-contract-b");
    {
        let mut t = db.txn();
        amadeus_bic::contract::deploy(&mut t, &pk_b, &wasm_b).unwrap();
        let _ = t.commit();
    }
    let wasm_a = load_wasm("test-contract-a");
    // Set a very low fuel limit so burn triggers gas limit
    let orch = Orchestrator::new_with_limit(10_000);
    // Seed a known state then ensure it remains unchanged on gas error (not strictly necessary here)
    let args = enc_list(&[vser::V::Bytes(pk_b.0.to_vec()), vser::V::Int(50_000)]);
    let res = orch.apply(&db, ctx(pk_a, pk_a), &wasm_a, "call_burn", &args);
    assert!(res.is_err(), "expected gas exhaustion to error");
    // No persisted side-effects should exist from B
    let key = helpers::ns_key_for(&pk_b.0, b"test", b"prewrite");
    let t = db.txn();
    assert!(t.get(Cf::ContractState, &key).is_none());
}

#[test]
fn depth_limit_rolls_back() {
    let db = DB::open_in_memory();
    let pk_a = Pk([0xAA; 48]);
    let pk_b = Pk([0xBB; 48]);
    let wasm_b = load_wasm("test-contract-b");
    {
        let mut t = db.txn();
        amadeus_bic::contract::deploy(&mut t, &pk_b, &wasm_b).unwrap();
        let _ = t.commit();
    }
    let wasm_a = load_wasm("test-contract-a");
    let orch = Orchestrator::new_with_limit(1_000_000);
    // Initiate deep mutual recursion: A.bounce(B, 100)
    let args = enc_list(&[vser::V::Bytes(pk_b.0.to_vec()), vser::V::Int(100)]);
    let res = orch.apply(&db, ctx(pk_a, pk_a), &wasm_a, "bounce", &args);
    assert!(res.is_err(), "expected depth abort");
    // Ensure no side-effects persisted in B
    let key = helpers::ns_key_for(&pk_b.0, b"test", b"depth_touch");
    let t = db.txn();
    assert!(t.get(Cf::ContractState, &key).is_none());
}
