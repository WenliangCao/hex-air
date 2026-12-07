//! The remote server's API key: in the macOS Keychain, one per server, read
//! once and kept in memory. `HEX_REMOTE_API_KEY` overrides it for one run.

use std::sync::Mutex;

use color_eyre::eyre::Result;
use zeroize::Zeroizing;

use super::RemoteSettings;

type Key = Zeroizing<String>;

/// The last server looked up and its key, so the window's and the engine's
/// frequent checks never reach the Keychain.
static CACHE: Mutex<Option<(String, Option<Key>)>> = Mutex::new(None);

/// The key saved for `settings`' server.
pub(crate) fn load(settings: &RemoteSettings) -> Option<Key> {
    if let Ok(key) = std::env::var("HEX_REMOTE_API_KEY")
        && !key.trim().is_empty()
    {
        return Some(Zeroizing::new(key.trim().to_owned()));
    }
    let account = settings.key_account()?;
    let mut cache = CACHE.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((cached, key)) = &*cache
        && *cached == account
    {
        return key.clone();
    }
    let key = match store::read(&account) {
        Ok(key) => key,
        Err(error) => {
            // Locked or denied: asked again next time instead of cached.
            tracing::warn!(%error, "could not read the remote API key");
            return None;
        }
    };
    *cache = Some((account, key.clone()));
    key
}

/// Saves `key` for `settings`' server.
pub(crate) fn save(settings: &RemoteSettings, key: &str) -> Result<()> {
    let account = settings
        .key_account()
        .ok_or_else(|| color_eyre::eyre::eyre!("the base URL names no server"))?;
    store::write(&account, key)?;
    *CACHE.lock().unwrap_or_else(|error| error.into_inner()) =
        Some((account, Some(Zeroizing::new(key.to_owned()))));
    Ok(())
}

#[cfg(all(target_os = "macos", not(test)))]
mod store {
    use color_eyre::eyre::{Result, WrapErr};
    use security_framework::passwords::{get_generic_password, set_generic_password};
    use zeroize::Zeroizing;

    const SERVICE: &str = "Hex Air remote transcription";
    /// `errSecItemNotFound`.
    const NOT_FOUND: i32 = -25300;

    pub(super) fn read(account: &str) -> Result<Option<super::Key>> {
        match get_generic_password(SERVICE, account) {
            Ok(bytes) => {
                let bytes = Zeroizing::new(bytes);
                Ok(Some(Zeroizing::new(
                    std::str::from_utf8(&bytes)
                        .wrap_err("the saved key is not text")?
                        .to_owned(),
                )))
            }
            Err(error) if error.code() == NOT_FOUND => Ok(None),
            Err(error) => Err(error).wrap_err("the Keychain refused"),
        }
    }

    pub(super) fn write(account: &str, key: &str) -> Result<()> {
        set_generic_password(SERVICE, account, key.as_bytes())
            .wrap_err("could not save the API key in the Keychain")
    }
}

/// Tests never touch the Keychain, and remote models run only on macOS.
#[cfg(any(not(target_os = "macos"), test))]
mod store {
    use color_eyre::eyre::{Result, bail};

    pub(super) fn read(_: &str) -> Result<Option<super::Key>> {
        Ok(None)
    }

    pub(super) fn write(_: &str, _: &str) -> Result<()> {
        bail!("API keys are saved only on macOS")
    }
}
