#![cfg_attr(all(target_arch = "wasm32", feature = "contract"), no_std)]
extern crate alloc;
use alloc::{string::String, vec::Vec};

/// Shared primitive types and lightweight codecs.
pub type Amount9 = u128; // 9-decimal fixed point (ASCII-encoded in storage)

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pk(pub [u8; 48]);

impl Pk {
    pub fn as_bytes(&self) -> &[u8; 48] {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Symbol(pub String);

#[derive(Clone, Debug)]
pub struct TxContext {
    pub epoch: u64,
    pub height: u64,
    pub tx_hash: [u8; 32],
    pub signer: Pk,
    pub origin: Pk, // alias of signer
    pub self_pk: Pk,
    pub caller: Pk,
    pub attached_symbol: Option<Symbol>,
    pub attached_amount: Option<Amount9>,
    // Extended entry/tx fields for env/mapenv parity
    pub entry_prev_hash: [u8; 32],
    pub entry_slot: u64,
    pub entry_prev_slot: u64,
    pub entry_signer: Pk,
    pub entry_vr: Vec<u8>,
    pub entry_vr_b3: [u8; 32],
    pub entry_dr: Vec<u8>,
    pub tx_index: u32,
    pub tx_nonce: Option<u64>,
    pub readonly: bool,
    pub seed: Option<Vec<u8>>,
    pub seedf64: f64,
    pub call_counter: u64,
    pub call_exec_points: u64,
    pub call_exec_points_remaining: u64,
}

pub mod codec {
    use alloc::{string::String, vec::Vec};
    // Placeholder VanillaSer-like helpers. Keep signatures stable to avoid drift.
    pub fn encode_bytes(v: &[u8]) -> Vec<u8> {
        v.to_vec()
    }
    pub fn encode_u128(v: u128) -> Vec<u8> {
        v.to_le_bytes().to_vec()
    }
    pub fn encode_str(s: &str) -> Vec<u8> {
        s.as_bytes().to_vec()
    }

    pub fn decode_u128(buf: &[u8]) -> Option<u128> {
        if buf.len() >= 16 {
            let mut a = [0u8; 16];
            a.copy_from_slice(&buf[..16]);
            Some(u128::from_le_bytes(a))
        } else {
            None
        }
    }
    pub fn decode_str(buf: &[u8]) -> Option<String> {
        String::from_utf8(buf.to_vec()).ok()
    }
}

/// ASCII integer helpers (no decimal point; 9-decimals are implicit).
pub mod ascii_amount {
    use super::Amount9;
    use alloc::{vec, vec::Vec};
    pub fn encode(amount: Amount9) -> Vec<u8> {
        itoa_u128(amount)
    }
    pub fn decode(bytes: &[u8]) -> Option<Amount9> {
        parse_u128_ascii(bytes)
    }

    fn itoa_u128(mut v: u128) -> Vec<u8> {
        if v == 0 {
            return vec![b'0'];
        }
        let mut buf = [0u8; 39]; // max 39 digits for u128
        let mut i = buf.len();
        while v > 0 {
            let d = (v % 10) as u8;
            v /= 10;
            i -= 1;
            buf[i] = b'0' + d;
        }
        buf[i..].to_vec()
    }
    fn parse_u128_ascii(bytes: &[u8]) -> Option<u128> {
        let mut v: u128 = 0;
        if bytes.is_empty() {
            return None;
        }
        for &b in bytes {
            if !b.is_ascii_digit() {
                return None;
            }
            let d = (b - b'0') as u128;
            v = v.checked_mul(10)?.checked_add(d)?;
        }
        Some(v)
    }
}

/// Key builders matching Elixir node keyspace conventions.
pub mod keys {
    use crate::Pk;
    use alloc::{format, string::String, vec::Vec};

    // Legacy string-based helpers (kept for compatibility where needed)
    pub fn coin_balance_key(pk_b58: &str, symbol: &str) -> Vec<u8> {
        format!("bic:coin:balance:{}:{}", pk_b58, symbol).into_bytes()
    }
    pub fn contract_bytecode_key(pk_b58: &str) -> Vec<u8> {
        format!("bic:contract:account:{}:bytecode", pk_b58).into_bytes()
    }
    pub fn wasm_kv_key(self_pk_b58: &str, ns: &str, key: &str) -> Vec<u8> {
        format!("wasm:{}:{}:{}", self_pk_b58, ns, key).into_bytes()
    }

    // Canonical full-pk helpers (PoC: full-hex encoding of the 48-byte pk)
    fn hex_pk(pk: &[u8; 48]) -> String {
        let mut s = String::with_capacity(96);
        for b in pk {
            use core::fmt::Write;
            let _ = write!(&mut s, "{:02x}", b);
        }
        s
    }
    pub fn coin_balance_key_for(pk: &Pk, symbol: &str) -> Vec<u8> {
        coin_balance_key(&hex_pk(&pk.0), symbol)
    }
    pub fn contract_bytecode_key_for(pk: &Pk) -> Vec<u8> {
        contract_bytecode_key(&hex_pk(&pk.0))
    }
}

/// VanillaSer codec (subset) matching ex/lib/misc/vanillaser.ex
pub mod vser {
    use alloc::vec::Vec;

    #[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
    pub enum V {
        Nil,
        Bool(bool),
        Int(i128),
        Bytes(Vec<u8>),
        List(Vec<V>),
        Map(Vec<(V, V)>),
    }

    pub fn enc_nil(out: &mut Vec<u8>) {
        out.push(0);
    }
    pub fn enc_bool(out: &mut Vec<u8>, b: bool) {
        out.push(if b { 1 } else { 2 });
    }
    pub fn enc_int(out: &mut Vec<u8>, n: i128) {
        out.push(3);
        enc_varint(out, n);
    }
    pub fn enc_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
        out.push(5);
        enc_varint(out, bytes.len() as i128);
        out.extend_from_slice(bytes);
    }
    pub fn enc_str(out: &mut Vec<u8>, s: &str) {
        enc_bytes(out, s.as_bytes());
    }
    pub fn enc_list(out: &mut Vec<u8>, items: &[V]) {
        out.push(6);
        enc_varint(out, items.len() as i128);
        for it in items {
            enc_value(out, it);
        }
    }
    pub fn enc_value(out: &mut Vec<u8>, v: &V) {
        match v {
            V::Nil => enc_nil(out),
            V::Bool(b) => enc_bool(out, *b),
            V::Int(n) => enc_int(out, *n),
            V::Bytes(b) => enc_bytes(out, b),
            V::List(xs) => enc_list(out, xs),
            V::Map(kvs) => {
                out.push(7);
                enc_varint(out, kvs.len() as i128);
                // sort by key lexicographically (Elixir sorts by key using Enum.sort_by/1)
                let mut sorted = kvs.clone();
                sorted.sort_by(|a, b| a.0.cmp(&b.0));
                for (k, v) in sorted.iter() {
                    enc_value(out, k);
                    enc_value(out, v);
                }
            }
        }
    }
    pub fn enc_varint(out: &mut Vec<u8>, n: i128) {
        if n == 0 {
            out.push(0);
            return;
        }
        let sign = if n >= 0 { 0u8 } else { 1u8 };
        let abs = n.unsigned_abs();
        let mut buf = Vec::new();
        let mut x = abs;
        while x > 0 {
            buf.push((x & 0xff) as u8);
            x >>= 8;
        }
        buf.reverse();
        let len = buf.len() as u8 & 0x7f;
        let header = (sign << 7) | len;
        out.push(header);
        out.extend_from_slice(&buf);
    }

    pub fn dec(mut input: &[u8]) -> Option<(V, &[u8])> {
        if input.is_empty() {
            return None;
        }
        let t = input[0];
        input = &input[1..];
        match t {
            0 => Some((V::Nil, input)),
            1 => Some((V::Bool(true), input)),
            2 => Some((V::Bool(false), input)),
            3 => {
                let (n, rest) = dec_varint(input)?;
                Some((V::Int(n), rest))
            }
            5 => {
                let (len, rest) = dec_varint(input)?;
                let len = len.max(0) as usize;
                if rest.len() < len {
                    return None;
                }
                let (bytes, rest2) = rest.split_at(len);
                Some((V::Bytes(bytes.to_vec()), rest2))
            }
            6 => {
                let (n, mut rest) = dec_varint(input)?;
                let n = n.max(0) as usize;
                let mut xs = Vec::with_capacity(n);
                for _ in 0..n {
                    let (v, r) = dec(rest)?;
                    xs.push(v);
                    rest = r;
                }
                Some((V::List(xs), rest))
            }
            7 => {
                let (n, mut rest) = dec_varint(input)?;
                let n = n.max(0) as usize;
                let mut kvs = Vec::with_capacity(n);
                for _ in 0..n {
                    let (k, r1) = dec(rest)?;
                    let (v, r2) = dec(r1)?;
                    kvs.push((k, v));
                    rest = r2;
                }
                Some((V::Map(kvs), rest))
            }
            _ => None,
        }
    }

    pub fn dec_varint(input: &[u8]) -> Option<(i128, &[u8])> {
        if input.is_empty() {
            return None;
        }
        let sign = (input[0] >> 7) & 1;
        let len = (input[0] & 0x7f) as usize;
        let rest = &input[1..];
        if rest.len() < len {
            return None;
        }
        let (bytes, rest2) = rest.split_at(len);
        let mut acc: u128 = 0;
        for &b in bytes {
            acc = (acc << 8) | (b as u128);
        }
        let val = if sign == 0 {
            acc as i128
        } else {
            -(acc as i128)
        };
        Some((val, rest2))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn roundtrip_ints_bytes_lists() {
            let items = vec![
                V::Int(0),
                V::Int(1),
                V::Int(-1),
                V::Int(12345678901234567890i128),
                V::Bytes(b"hello".to_vec()),
                V::List(vec![V::Int(42), V::Bytes(b"x".to_vec())]),
            ];
            let mut buf = Vec::new();
            enc_list(&mut buf, &items);
            let (v, rest) = dec(&buf).expect("decode");
            assert!(rest.is_empty());
            assert_eq!(v, V::List(items));
        }
    }
}

/// Shared protocol constants.
pub mod constants {
    /// AMM fee denominator and basis points.
    pub const AMM_FEE_DEN: u128 = 10_000;
    pub const AMM_FEE_BPS: u128 = 30; // 30 bps
}
