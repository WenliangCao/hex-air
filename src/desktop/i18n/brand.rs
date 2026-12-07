//! Hex Air's name in upstream's copy. Upstream's strings and translations say
//! Hex and stay untouched, so merges stay clean; [`super::tr`] renames what it
//! returns, and `brand` the few visible strings that skip it.

use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

/// `text` with the app's own name. Only Hex Air changes it. Each renamed string
/// is kept for the life of the app, so pass fixed copy, not what people write.
pub(crate) fn brand(text: &str) -> &str {
    static RENAMED: LazyLock<RwLock<HashMap<String, &'static str>>> =
        LazyLock::new(Default::default);
    if !crate::app_paths::is_hex_air() || !(text.contains("Hex") || text.contains(CONFIG)) {
        return text;
    }
    if let Some(renamed) = RENAMED
        .read()
        .unwrap_or_else(|error| error.into_inner())
        .get(text)
    {
        return renamed;
    }
    let renamed: &'static str = rename(text).leak();
    RENAMED
        .write()
        .unwrap_or_else(|error| error.into_inner())
        .insert(text.to_owned(), renamed);
    renamed
}

const CONFIG: &str = ".config/hex/";

/// Renames the word Hex. "Hex Microphone" stays: it is the name its driver gives
/// the device in every app's microphone list.
fn rename(text: &str) -> String {
    let mut renamed = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(at) = rest.find("Hex") {
        let (before, after) = (&rest[..at], &rest[at + 3..]);
        renamed.push_str(before);
        renamed.push_str("Hex");
        let is_word = !renamed[..renamed.len() - 3].ends_with(|c: char| c.is_ascii_alphanumeric())
            && !after.starts_with(|c: char| c.is_ascii_alphanumeric());
        if is_word && !after.starts_with(" Air") && !after.starts_with(" Microphone") {
            renamed.push_str(" Air");
        }
        rest = after;
    }
    renamed.push_str(rest);
    renamed.replace(CONFIG, ".config/hex-air/")
}

#[cfg(test)]
mod tests {
    use super::rename;

    #[test]
    fn only_the_apps_own_name_changes() {
        for (text, renamed) in [
            ("Start using Hex", "Start using Hex Air"),
            (
                "Hex's shortcut didn't start.",
                "Hex Air's shortcut didn't start.",
            ),
            ("让 Hex 听见你并替你输入", "让 Hex Air 听见你并替你输入"),
            ("“Hex”を開く", "“Hex Air”を開く"),
            (
                "Hex Microphone is the system default, so Hex listens to {}",
                "Hex Microphone is the system default, so Hex Air listens to {}",
            ),
            (
                "~/.config/hex/hex.config.ts",
                "~/.config/hex-air/hex.config.ts",
            ),
            ("HexMicrophone.driver", "HexMicrophone.driver"),
            ("Run `hex status`", "Run `hex status`"),
        ] {
            assert_eq!(rename(text), renamed);
            assert_eq!(rename(renamed), renamed, "renaming twice changes nothing");
        }
    }
}
