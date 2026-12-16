//! Integration secrets in the system keychain (design D7): one item per integration and variable, read only when
//! `ove integrations serve` starts that integration's server. The UI learns only whether a secret is set.

use crate::fail::Fail;

/// The keychain service every integration secret is under.
pub const SERVICE: &str = "OpenVideoEditor Integrations";

/// Where secrets live. The real one is [`Keychain`]; tests use an in-memory map.
pub trait SecretStore {
    fn set(&self, id: &str, env: &str, value: &str) -> Result<(), Fail>;
    fn get(&self, id: &str, env: &str) -> Result<Option<String>, Fail>;
    fn delete(&self, id: &str, env: &str) -> Result<(), Fail>;
}

fn account(id: &str, env: &str) -> String {
    format!("{id}/{env}")
}

/// The system keychain (macOS Keychain, Windows Credential Manager).
pub struct Keychain;

impl SecretStore for Keychain {
    fn set(&self, id: &str, env: &str, value: &str) -> Result<(), Fail> {
        let value = value.trim();
        if value.is_empty() {
            return Err(Fail::new("integrations.secret", "the secret is empty"));
        }
        keyring::Entry::new(SERVICE, &account(id, env))
            .and_then(|e| e.set_password(value))
            .map_err(|e| Fail::new("integrations.keychain", format!("the keychain refused the secret: {e}")))
    }

    fn get(&self, id: &str, env: &str) -> Result<Option<String>, Fail> {
        match keyring::Entry::new(SERVICE, &account(id, env)).and_then(|e| e.get_password()) {
            Ok(v) => Ok(Some(v)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(Fail::new("integrations.keychain", format!("the keychain could not be read: {e}"))),
        }
    }

    fn delete(&self, id: &str, env: &str) -> Result<(), Fail> {
        match keyring::Entry::new(SERVICE, &account(id, env)).and_then(|e| e.delete_credential()) {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(Fail::new("integrations.keychain", format!("the keychain could not remove the secret: {e}"))),
        }
    }
}

/// Which declared secrets are set (never their values).
pub fn status(store: &dyn SecretStore, id: &str, envs: &[String]) -> Vec<(String, bool)> {
    envs.iter().map(|e| (e.clone(), matches!(store.get(id, e), Ok(Some(_))))).collect()
}

#[cfg(test)]
pub(crate) mod memory {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// An in-memory secret store for tests.
    #[derive(Default)]
    pub struct Memory(pub Mutex<BTreeMap<String, String>>);

    impl SecretStore for Memory {
        fn set(&self, id: &str, env: &str, value: &str) -> Result<(), Fail> {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(account(id, env), value.into());
            Ok(())
        }
        fn get(&self, id: &str, env: &str) -> Result<Option<String>, Fail> {
            Ok(self.0.lock().unwrap_or_else(|e| e.into_inner()).get(&account(id, env)).cloned())
        }
        fn delete(&self, id: &str, env: &str) -> Result<(), Fail> {
            self.0.lock().unwrap_or_else(|e| e.into_inner()).remove(&account(id, env));
            Ok(())
        }
    }
}
