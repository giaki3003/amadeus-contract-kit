//! Tx → Execution → Mutations pipeline (skeleton).
use amadeus_bic as bic;
use amadeus_types::TxContext;
use amadeus_types::{vser, Pk};
use amadeus_wasm_executor::{BuiltinCall, ExecError, ExecOutput, Executor, GasError, Host};
use rocksv10::{Cf, Mut, Txn, DB};

pub struct InMemHost<'a> {
    pub ctx: TxContext,
    pub txn: Txn<'a>,
    pub logs: Vec<Vec<u8>>,
    pub gas: u64,
    pub gas_limit: u64,
    pub call_depth: u32,
}

impl<'a> Host for InMemHost<'a> {
    fn ctx(&self) -> &TxContext {
        &self.ctx
    }
    fn charge_gas(&mut self, amount: u64) -> Result<(), amadeus_wasm_executor::GasError> {
        self.gas = self.gas.saturating_add(amount);
        if self.gas > self.gas_limit {
            Err(amadeus_wasm_executor::GasError::Exhausted)
        } else {
            Ok(())
        }
    }
    fn emit_log(&mut self, bytes: &[u8]) {
        self.logs.push(bytes.to_vec());
    }
    fn kv_get(&mut self, key: &[u8]) -> Option<Vec<u8>> {
        self.txn.get(Cf::ContractState, key)
    }
    fn kv_put(&mut self, key: &[u8], val: &[u8]) {
        self.txn.put(Cf::ContractState, key, val)
    }
    fn kv_del(&mut self, key: &[u8]) {
        self.txn.del(Cf::ContractState, key)
    }
    fn kv_scan_prefix(&mut self, prefix: &[u8], _limit: u32) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.txn.prefix(Cf::ContractState, prefix).collect()
    }
    fn call_builtin(&mut self, call: BuiltinCall, input: &[u8]) -> Result<Vec<u8>, ExecError> {
        let (v, rest) = vser::dec(input).ok_or(ExecError::Abort("decode"))?;
        if !rest.is_empty() {
            return Err(ExecError::Abort("trailing"));
        }
        let list = match v {
            vser::V::List(xs) => xs,
            _ => return Err(ExecError::Abort("not_list")),
        };
        match call {
            BuiltinCall::CoinTransfer => {
                // Either caller->self [symbol, amount] or self->to [symbol, to, amount]
                if list.len() == 2 {
                    let sym = match &list[0] {
                        vser::V::Bytes(b) => {
                            core::str::from_utf8(b).map_err(|_| ExecError::Abort("sym"))?
                        }
                        _ => return Err(ExecError::Abort("sym")),
                    };
                    let amt = match &list[1] {
                        vser::V::Int(n) if *n >= 0 => *n as u128,
                        _ => return Err(ExecError::Abort("amt")),
                    };
                    let from = &self.ctx.signer;
                    let to = &self.ctx.self_pk;
                    bic::coin::transfer(&mut self.txn, from, to, sym, amt)
                        .map_err(|_| ExecError::Abort("insufficient"))?;
                    Ok(Vec::new())
                } else if list.len() == 3 {
                    let sym = match &list[0] {
                        vser::V::Bytes(b) => {
                            core::str::from_utf8(b).map_err(|_| ExecError::Abort("sym"))?
                        }
                        _ => return Err(ExecError::Abort("sym")),
                    };
                    let to = match &list[1] {
                        vser::V::Bytes(b) if b.len() == 48 => {
                            let mut a = [0u8; 48];
                            a.copy_from_slice(b);
                            Pk(a)
                        }
                        _ => return Err(ExecError::Abort("to")),
                    };
                    let amt = match &list[2] {
                        vser::V::Int(n) if *n >= 0 => *n as u128,
                        _ => return Err(ExecError::Abort("amt")),
                    };
                    let from = &self.ctx.self_pk;
                    bic::coin::transfer(&mut self.txn, from, &to, sym, amt)
                        .map_err(|_| ExecError::Abort("insufficient"))?;
                    Ok(Vec::new())
                } else {
                    Err(ExecError::Abort("args"))
                }
            }
            BuiltinCall::CoinBalance => {
                if list.len() != 2 {
                    return Err(ExecError::Abort("args"));
                }
                let who = match &list[0] {
                    vser::V::Bytes(b) if b.len() == 48 => {
                        let mut a = [0u8; 48];
                        a.copy_from_slice(b);
                        Pk(a)
                    }
                    _ => return Err(ExecError::Abort("pk")),
                };
                let sym = match &list[1] {
                    vser::V::Bytes(b) => {
                        core::str::from_utf8(b).map_err(|_| ExecError::Abort("sym"))?
                    }
                    _ => return Err(ExecError::Abort("sym")),
                };
                let bal = bic::coin::balance_of(&self.txn, &who, sym);
                Ok(amadeus_types::ascii_amount::encode(bal))
            }
            BuiltinCall::ContractDeploy => {
                if list.len() != 1 {
                    return Err(ExecError::Abort("args"));
                }
                let wasm = match &list[0] {
                    vser::V::Bytes(b) => b.clone(),
                    _ => return Err(ExecError::Abort("wasm")),
                };
                bic::contract::deploy(&mut self.txn, &self.ctx.signer, &wasm)
                    .map_err(|_| ExecError::Abort("deploy"))?;
                Ok(Vec::new())
            }
            _ => Err(ExecError::Unimplemented),
        }
    }
    fn call_contract(
        &mut self,
        callee_pk: [u8; 48],
        func: &str,
        args: &[u8],
    ) -> Result<Vec<u8>, ExecError> {
        const MAX_CALL_DEPTH: u32 = 32;
        if self.call_depth >= MAX_CALL_DEPTH {
            return Err(ExecError::Abort("depth"));
        }
        let callee = Pk(callee_pk);
        let wasm =
            bic::contract::bytecode_of(&self.txn, &callee).ok_or(ExecError::Abort("no_code"))?;
        if self.gas >= self.gas_limit {
            return Err(ExecError::Gas(GasError::Exhausted));
        }
        let remaining = self.gas_limit.saturating_sub(self.gas);
        let prev = {
            let prev = self.ctx.clone();
            self.ctx.caller = self.ctx.self_pk;
            self.ctx.self_pk = callee;
            prev
        };
        self.call_depth += 1;
        let child = Executor::<InMemHost<'_>>::new();
        let res = child.execute(&wasm, func, args, self, Some(remaining));
        match res {
            Ok(out) => {
                self.ctx = prev; // pop
                self.call_depth -= 1;
                self.gas = self.gas.saturating_add(out.gas_used);
                Ok(out.ret)
            }
            Err(e) => {
                self.ctx = prev;
                self.call_depth -= 1;
                Err(e)
            }
        }
    }
}

pub struct Orchestrator {
    exec: Executor<InMemHost<'static>>,
    fuel_limit: u64,
}

impl Orchestrator {
    pub fn new() -> Self {
        Self {
            exec: Executor::new(),
            fuel_limit: 50_000_000,
        }
    }
    pub fn new_with_limit(fuel_limit: u64) -> Self {
        Self {
            exec: Executor::new(),
            fuel_limit,
        }
    }

    pub fn apply(
        &self,
        db: &DB,
        ctx: TxContext,
        code: &[u8],
        func: &str,
        args: &[u8],
    ) -> Result<(ExecOutput, Vec<Mut>), ExecError> {
        // Begin Txn
        let txn = db.txn();
        let mut host = InMemHost {
            ctx,
            txn,
            logs: vec![],
            gas: 0,
            gas_limit: self.fuel_limit,
            call_depth: 0,
        };
        match self
            .exec
            .execute(code, func, args, &mut host, Some(self.fuel_limit))
        {
            Ok(mut out) => {
                let gas_total = out.gas_used.saturating_add(host.gas);
                if gas_total > self.fuel_limit {
                    host.txn.rollback();
                    return Err(ExecError::Gas(amadeus_wasm_executor::GasError::Exhausted));
                }
                out.logs = host.logs.clone();
                // Sum instruction metering (if any) and host-side gas charges
                out.gas_used = gas_total;
                let muts = host.txn.commit();
                Ok((out, muts))
            }
            Err(e) => {
                host.txn.rollback();
                Err(e)
            }
        }
    }
}

impl Default for Orchestrator {
    fn default() -> Self {
        Self::new()
    }
}

/// Deterministic hashing of mutations (placeholder; integrate blake3 later).
pub fn mutations_hash(muts: &[Mut]) -> [u8; 32] {
    use blake3::Hasher;
    let mut h = Hasher::new();
    for m in muts {
        match m {
            Mut::Put { key, val } => {
                h.update(&[0x01]);
                h.update(&(key.len() as u64).to_le_bytes());
                h.update(key);
                h.update(&(val.len() as u64).to_le_bytes());
                h.update(val);
            }
            Mut::Del { key } => {
                h.update(&[0x02]);
                h.update(&(key.len() as u64).to_le_bytes());
                h.update(key);
            }
            Mut::SetBit { key, idx, page } => {
                h.update(&[0x03]);
                h.update(&(key.len() as u64).to_le_bytes());
                h.update(key);
                h.update(&(*idx as u64).to_le_bytes());
                h.update(&(*page as u64).to_le_bytes());
            }
        }
    }
    let out = h.finalize();
    *out.as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use amadeus_types::{ascii_amount, keys, Pk, TxContext};

    fn ctx(signer: [u8; 48], self_pk: [u8; 48]) -> TxContext {
        TxContext {
            epoch: 1,
            height: 1,
            tx_hash: [0u8; 32],
            signer: Pk(signer),
            origin: Pk(signer),
            self_pk: Pk(self_pk),
            caller: Pk(signer),
            attached_symbol: None,
            attached_amount: None,
            entry_prev_hash: [0u8; 32],
            entry_slot: 0,
            entry_prev_slot: 0,
            entry_signer: Pk(signer),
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

    fn coin_key_for(pk: &Pk, symbol: &str) -> Vec<u8> {
        keys::coin_balance_key_for(pk, symbol)
    }

    #[test]
    fn builtin_coin_transfer_and_balance() {
        let db = DB::open_in_memory();
        let signer = [0x11u8; 48];
        let selfpk = [0x22u8; 48];
        // credit signer with 1000 AMA
        let mut t = db.txn();
        let k = coin_key_for(&Pk(signer), "AMA");
        t.put(Cf::ContractState, &k, &ascii_amount::encode(1000));
        let _ = t.commit();

        let mut host = InMemHost {
            ctx: ctx(signer, selfpk),
            txn: db.txn(),
            logs: vec![],
            gas: 0,
            gas_limit: 50_000_000,
            call_depth: 0,
        };
        // caller -> self: [symbol, amount]
        let mut buf = Vec::new();
        let items = vec![vser::V::Bytes(b"AMA".to_vec()), vser::V::Int(600)];
        vser::enc_list(&mut buf, &items);
        let _ = host.call_builtin(BuiltinCall::CoinTransfer, &buf).unwrap();
        let muts = host.txn.commit();
        assert!(!muts.is_empty());

        // check balances
        let t2 = db.txn();
        let k_signer = coin_key_for(&Pk(signer), "AMA");
        let k_self = coin_key_for(&Pk(selfpk), "AMA");
        let bal_signer =
            ascii_amount::decode(&t2.get(Cf::ContractState, &k_signer).unwrap()).unwrap();
        let bal_self = ascii_amount::decode(&t2.get(Cf::ContractState, &k_self).unwrap()).unwrap();
        assert_eq!(bal_signer, 400);
        assert_eq!(bal_self, 600);

        // balance_of(self)
        let mut host = InMemHost {
            ctx: ctx(signer, selfpk),
            txn: db.txn(),
            logs: vec![],
            gas: 0,
            gas_limit: 50_000_000,
            call_depth: 0,
        };
        let mut buf = Vec::new();
        let items = vec![
            vser::V::Bytes(selfpk.to_vec()),
            vser::V::Bytes(b"AMA".to_vec()),
        ];
        vser::enc_list(&mut buf, &items);
        let out = host.call_builtin(BuiltinCall::CoinBalance, &buf).unwrap();
        let n = ascii_amount::decode(&out).unwrap();
        assert_eq!(n, 600);

        // self -> dest: [symbol, to_pk, amount]
        let mut host = InMemHost {
            ctx: ctx(signer, selfpk),
            txn: db.txn(),
            logs: vec![],
            gas: 0,
            gas_limit: 50_000_000,
            call_depth: 0,
        };
        let dest = [0x33u8; 48];
        let mut buf = Vec::new();
        let items = vec![
            vser::V::Bytes(b"AMA".to_vec()),
            vser::V::Bytes(dest.to_vec()),
            vser::V::Int(100),
        ];
        vser::enc_list(&mut buf, &items);
        host.call_builtin(BuiltinCall::CoinTransfer, &buf).unwrap();
        let _ = host.txn.commit();

        let t3 = db.txn();
        let k_self = coin_key_for(&Pk(selfpk), "AMA");
        let k_dest = coin_key_for(&Pk(dest), "AMA");
        let bal_self = ascii_amount::decode(&t3.get(Cf::ContractState, &k_self).unwrap()).unwrap();
        let bal_dest = ascii_amount::decode(&t3.get(Cf::ContractState, &k_dest).unwrap()).unwrap();
        assert_eq!(bal_self, 500);
        assert_eq!(bal_dest, 100);
    }
}
