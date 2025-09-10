use amadeus_bic::coin;
use amadeus_types::{ascii_amount, Pk};
use rocksv10::{Cf, DB};

fn seed(db: &DB, pk: &Pk, symbol: &str, amt: u128) {
    let mut t = db.txn();
    let key = amadeus_types::keys::coin_balance_key_for(pk, symbol);
    t.put(Cf::ContractState, &key, &ascii_amount::encode(amt));
    let _ = t.commit();
}

#[test]
fn coin_transfer_and_balance() {
    let db = DB::open_in_memory();
    let a = Pk([0x11u8; 48]);
    let b = Pk([0x22u8; 48]);
    seed(&db, &a, "AMA", 1000);
    let mut t = db.txn();
    coin::transfer(&mut t, &a, &b, "AMA", 600).unwrap();
    let _ = t.commit();
    let t2 = db.txn();
    assert_eq!(coin::balance_of(&t2, &a, "AMA"), 400);
    assert_eq!(coin::balance_of(&t2, &b, "AMA"), 600);
}
