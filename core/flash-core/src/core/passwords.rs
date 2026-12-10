//! Password-manager methods on `Core`: secret fetch, Bitwarden unlock/lock/expire, and test hook.

use std::path::Path;

use super::Core;
use crate::error::Error;
use crate::plugins::passwords::Provider;

impl Core {
    /// Queues a secret fetch for the request id in `arg` (`COPY_SECRET` action arg) and returns
    /// its run id at once. One [`crate::Event::SecretReady`] with that run id follows unless
    /// shutdown starts first.
    pub fn fetch_secret(&self, arg: &str) -> Result<u64, Error> {
        self.refuse_when_closing_lock_free()?;
        let Some(passwords) = &self.passwords else {
            return Err(Error::InvalidArgument { what: "passwords" });
        };
        passwords.fetch_secret(arg)
    }

    /// Starts an asynchronous Bitwarden unlock using `master_password` and returns its run id.
    /// One [`crate::Event::VaultState`] with that run id follows unless shutdown starts first.
    pub fn unlock_passwords(&self, master_password: &[u8]) -> Result<u64, Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.bitwarden_enabled {
            return Err(Error::InvalidArgument { what: "bitwarden" });
        }
        let Some(passwords) = &self.passwords else {
            return Err(Error::InvalidArgument { what: "bitwarden" });
        };
        passwords.unlock_bitwarden(master_password)
    }

    /// Locks the Bitwarden vault immediately in RAM, drops its cached list and pending requests,
    /// queues `bw lock`, and posts `VaultState::Locked`. Idempotent when already locked.
    pub fn lock_passwords(&self) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.bitwarden_enabled {
            return Err(Error::InvalidArgument { what: "bitwarden" });
        }
        let Some(passwords) = &self.passwords else {
            return Err(Error::InvalidArgument { what: "bitwarden" });
        };
        passwords.lock_bitwarden()
    }

    /// Checks Bitwarden's idle lock deadline: locks if expired, or reposts `VaultState::Unlocked`
    /// with the remaining milliseconds so the app can re-arm its timer.
    pub fn expire_passwords(&self) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if !self.bitwarden_enabled {
            return Err(Error::InvalidArgument { what: "bitwarden" });
        }
        let Some(passwords) = &self.passwords else {
            return Err(Error::InvalidArgument { what: "bitwarden" });
        };
        passwords.expire_bitwarden()
    }

    /// Unstable test hook: overrides the executable path for a named program purpose
    /// (`"onepassword"` or `"bitwarden"`).
    pub fn test_set_program(&self, purpose: &str, path: &Path) -> Result<(), Error> {
        self.refuse_when_closing_lock_free()?;
        if path.as_os_str().is_empty() {
            return Err(Error::InvalidArgument { what: "path" });
        }
        let provider = match purpose {
            "onepassword" => Provider::OnePassword,
            "bitwarden" => Provider::Bitwarden,
            _ => return Err(Error::InvalidArgument { what: "purpose" }),
        };
        let Some(passwords) = &self.passwords else {
            return Err(Error::InvalidArgument { what: "passwords" });
        };
        passwords.set_test_program(provider, path.to_path_buf());
        Ok(())
    }
}
