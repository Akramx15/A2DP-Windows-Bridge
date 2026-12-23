//! The role `Pairing`: the link keys. LE keys are none yet.

use bt_api::{CtkdOutcome, ImportedLeBond, LeBondAdded, LeKeys, Pairing, PairingBackup, addr_str};

use crate::StackHost;
use crate::state::Addr;

impl StackHost {
    fn local(&self) -> Option<Addr> {
        self.stack.controller().addr.map(|a| a.0)
    }
}

impl Pairing for StackHost {
    fn forget_link_key(&self, addr: [u8; 6]) -> bool {
        self.keys.forget(addr, self.local());
        true
    }

    fn take_pairing(&self, addr: [u8; 6], classic: bool, _le: bool) -> Option<PairingBackup> {
        let link_key = self.keys.with(|k| {
            let key = if classic { k.get(&addr) } else { None };
            if key.is_some() {
                k.delete(&addr);
            }
            key
        });
        tracing::info!(
            "pairing of {} taken out on this adapter: link key {}, 0 LE bond(s)",
            addr_str(&addr),
            if link_key.is_some() { "yes" } else { "none" }
        );
        Some(PairingBackup { addr, adapter: self.local(), link_key, le_bonds: Vec::new() })
    }

    /// LE bonds in the backup cannot go back here: None with any, so that
    /// the caller keeps them for a stack that has LE
    fn restore_pairing(&self, backup: &PairingBackup) -> Option<usize> {
        if backup.adapter.is_some() && self.local() != backup.adapter {
            tracing::warn!("pairing of {}: another adapter runs now, not put back", addr_str(&backup.addr));
            return None;
        }
        let mut back = 0;
        if let Some((key, key_type)) = &backup.link_key {
            self.keys.with(|k| {
                if k.get(&backup.addr).is_none() {
                    k.put(&backup.addr, key, *key_type);
                    back += 1;
                }
            });
        }
        tracing::info!("pairing of {}: {back} key(s) put back", addr_str(&backup.addr));
        backup.le_bonds.is_empty().then_some(back)
    }

    fn forget_le_bond(&self, _addr: [u8; 6]) -> bool {
        false
    }

    fn forget_link_key_only(&self, addr: [u8; 6]) -> bool {
        self.forget_link_key(addr)
    }

    fn store_link_key(&self, addr: [u8; 6], key: [u8; 16], key_type: i32) -> bool {
        self.keys.with(|k| k.put(&addr, &key, key_type));
        true
    }

    fn le_keys(&self, _addr: [u8; 6]) -> Option<Result<LeKeys, CtkdOutcome>> {
        Some(Err(CtkdOutcome::NoLe))
    }

    fn add_le_bond(&self, _classic: [u8; 6], _bond: ImportedLeBond) -> Option<LeBondAdded> {
        Some(LeBondAdded::NoLe)
    }
}
