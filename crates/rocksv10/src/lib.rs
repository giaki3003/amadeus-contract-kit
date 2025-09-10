//! Deterministic wrapper API over RocksDB v10 (skeleton, in-memory impl).
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cf {
    Default,
    EntryByHeight,
    EntryBySlot,
    ConsensusByEntryHash,
    MyAttestationForEntry,
    Muts,
    MutsRev,
    ContractState,
}

#[derive(Clone, Debug)]
pub enum Value {
    Raw(Vec<u8>),
    Int(u128),
    Term(Vec<u8>),
}

#[derive(Clone, Debug)]
pub enum Mut {
    Put { key: Vec<u8>, val: Vec<u8> },
    Del { key: Vec<u8> },
    SetBit { key: Vec<u8>, idx: u32, page: u32 },
}

#[derive(Clone)]
pub struct DB {
    inner: Arc<Mutex<DBData>>,
}

#[derive(Default)]
struct DBData {
    cfs: HashMap<Cf, BTreeMap<Vec<u8>, Vec<u8>>>,
}

pub struct Txn<'a> {
    db: &'a DB,
    overlay: HashMap<Cf, BTreeMap<Vec<u8>, Vec<u8>>>,
    deletes: HashMap<Cf, BTreeSet<Vec<u8>>>,
    muts: Vec<Mut>,
}

impl DB {
    pub fn open_in_memory() -> Self {
        let mut cfs = HashMap::new();
        for cf in [
            Cf::Default,
            Cf::EntryByHeight,
            Cf::EntryBySlot,
            Cf::ConsensusByEntryHash,
            Cf::MyAttestationForEntry,
            Cf::Muts,
            Cf::MutsRev,
            Cf::ContractState,
        ] {
            cfs.insert(cf, BTreeMap::new());
        }
        DB {
            inner: Arc::new(Mutex::new(DBData { cfs })),
        }
    }
    pub fn txn(&self) -> Txn<'_> {
        Txn {
            db: self,
            overlay: HashMap::new(),
            deletes: HashMap::new(),
            muts: Vec::new(),
        }
    }
}

impl<'a> Txn<'a> {
    pub fn get(&self, cf: Cf, k: &[u8]) -> Option<Vec<u8>> {
        if let Some(delset) = self.deletes.get(&cf) {
            if delset.contains(k) {
                return None;
            }
        }
        if let Some(map) = self.overlay.get(&cf) {
            if let Some(v) = map.get(k) {
                return Some(v.clone());
            }
        }
        let guard = self.db.inner.lock().unwrap();
        guard.cfs.get(&cf).and_then(|m| m.get(k).cloned())
    }
    pub fn put(&mut self, cf: Cf, k: &[u8], v: &[u8]) {
        self.overlay
            .entry(cf)
            .or_default()
            .insert(k.to_vec(), v.to_vec());
        if let Some(delset) = self.deletes.get_mut(&cf) {
            delset.remove(k);
        }
        self.muts.push(Mut::Put {
            key: k.to_vec(),
            val: v.to_vec(),
        });
    }
    pub fn del(&mut self, cf: Cf, k: &[u8]) {
        self.overlay.entry(cf).or_default().remove(k);
        self.deletes.entry(cf).or_default().insert(k.to_vec());
        self.muts.push(Mut::Del { key: k.to_vec() });
    }

    pub fn prefix(&self, cf: Cf, p: &[u8]) -> PrefixIter {
        // Merge view: base + overlay - deletes
        let mut out: BTreeMap<Vec<u8>, Vec<u8>> = BTreeMap::new();
        {
            let guard = self.db.inner.lock().unwrap();
            if let Some(base) = guard.cfs.get(&cf) {
                for (k, v) in base
                    .range(p.to_vec()..)
                    .take_while(|(k, _)| k.starts_with(p))
                {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
        if let Some(ov) = self.overlay.get(&cf) {
            for (k, v) in ov.range(p.to_vec()..).take_while(|(k, _)| k.starts_with(p)) {
                out.insert(k.clone(), v.clone());
            }
        }
        if let Some(del) = self.deletes.get(&cf) {
            for k in del.iter().filter(|k| k.starts_with(p)) {
                out.remove(k);
            }
        }
        PrefixIter {
            inner: out.into_iter(),
        }
    }

    pub fn commit(self) -> Vec<Mut> {
        let mut guard = self.db.inner.lock().unwrap();
        for (cf, ov) in self.overlay.into_iter() {
            let map = guard.cfs.get_mut(&cf).unwrap();
            for (k, v) in ov {
                map.insert(k, v);
            }
        }
        for (cf, dels) in self.deletes.into_iter() {
            let map = guard.cfs.get_mut(&cf).unwrap();
            for k in dels {
                map.remove(&k);
            }
        }
        self.muts
    }
    pub fn rollback(self) {
        let _ = self;
    }
}

pub struct PrefixIter {
    inner: std::collections::btree_map::IntoIter<Vec<u8>, Vec<u8>>,
}
impl Iterator for PrefixIter {
    type Item = (Vec<u8>, Vec<u8>);
    fn next(&mut self) -> Option<Self::Item> {
        self.inner.next()
    }
}
