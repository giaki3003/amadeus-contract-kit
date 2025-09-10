//! Built-In Contracts (skeleton): Coin, Contract, Epoch.
use amadeus_types::{ascii_amount, keys};
use amadeus_types::{Amount9, Pk};
use rocksv10::{Cf, Txn};

pub mod coin {
    use super::*;

    #[derive(Debug)]
    pub enum Error {
        Insufficient,
        InvalidSymbol,
    }

    fn read_int(db: &Txn<'_>, k: &[u8]) -> Result<Amount9, Error> {
        let v = db.get(Cf::ContractState, k);
        Ok(v.and_then(|b| ascii_amount::decode(&b)).unwrap_or(0))
    }
    fn write_int(db: &mut Txn<'_>, k: &[u8], v: Amount9) {
        db.put(Cf::ContractState, k, &ascii_amount::encode(v));
    }

    fn valid_symbol(sym: &str) -> bool {
        let n = sym.len();
        (3..=10).contains(&n) && sym.chars().all(|c| c.is_ascii_uppercase())
    }

    pub fn transfer(
        db: &mut Txn<'_>,
        from: &Pk,
        to: &Pk,
        symbol: &str,
        amt: Amount9,
    ) -> Result<(), Error> {
        if !valid_symbol(symbol) {
            return Err(Error::InvalidSymbol);
        }
        let k_from = keys::coin_balance_key_for(from, symbol);
        let k_to = keys::coin_balance_key_for(to, symbol);
        let a_from = read_int(db, &k_from)?;
        if a_from < amt {
            return Err(Error::Insufficient);
        }
        let a_to = read_int(db, &k_to)?;
        write_int(db, &k_from, a_from - amt);
        write_int(db, &k_to, a_to.saturating_add(amt));
        Ok(())
    }

    pub fn balance_of(db: &Txn<'_>, who: &Pk, symbol: &str) -> Amount9 {
        if !valid_symbol(symbol) {
            return 0;
        }
        let k = keys::coin_balance_key_for(who, symbol);
        read_int(db, &k).unwrap_or(0)
    }
}

pub mod contract {
    use super::*;
    #[derive(Debug)]
    pub enum Error {
        Invalid,
    }

    pub fn deploy(db: &mut Txn<'_>, caller: &Pk, wasm: &[u8]) -> Result<(), Error> {
        let k = keys::contract_bytecode_key_for(caller);
        db.put(Cf::ContractState, &k, wasm);
        Ok(())
    }

    pub fn bytecode_of(db: &Txn<'_>, account: &Pk) -> Option<Vec<u8>> {
        let k = keys::contract_bytecode_key_for(account);
        db.get(Cf::ContractState, &k)
    }
}
pub mod epoch { /* minimal read-only hooks as needed */
}
