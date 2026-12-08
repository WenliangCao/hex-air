//! Saved cloud configurations. The active profile always occupies the original
//! `remote_transcription` field, so the existing engine, CLI and per-server
//! Keychain lookup use it without a migration or a second dispatch path.
use std::collections::BTreeMap;
use std::str::FromStr;

use color_eyre::eyre::{Result, eyre};
use serde::{Deserialize, Serialize};

use super::AppSettings;
use crate::desktop::i18n::en_zh;
use crate::transcription::models::{AUTO_LANGUAGE, TranscriptionModelId};
use crate::transcription::remote::{Protocol, RemoteSettings, key};

#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
)]
#[serde(try_from = "String", into = "String")]
pub(crate) enum CloudProfileId {
    #[default]
    Legacy,
    Saved(u64),
}

impl std::fmt::Display for CloudProfileId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Legacy => f.write_str("remote"),
            Self::Saved(id) => write!(f, "remote-{id:016x}"),
        }
    }
}

impl FromStr for CloudProfileId {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        if text == "remote" {
            return Ok(Self::Legacy);
        }
        let digits = text
            .strip_prefix("remote-")
            .ok_or("invalid cloud profile ID")?;
        if digits.len() != 16
            || !digits
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err("invalid cloud profile ID");
        }
        u64::from_str_radix(digits, 16)
            .map(Self::Saved)
            .map_err(|_| "invalid cloud profile ID")
    }
}

impl TryFrom<String> for CloudProfileId {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<CloudProfileId> for String {
    fn from(id: CloudProfileId) -> Self {
        id.to_string()
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct ParkedProfile {
    settings: RemoteSettings,
    language: String,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub(crate) struct CloudProfileCatalog {
    active: CloudProfileId,
    parked: BTreeMap<CloudProfileId, ParkedProfile>,
}

impl AppSettings {
    pub fn remember_transcription(
        &mut self,
        selection: crate::transcription::models::TranscriptionSelection,
    ) {
        self.transcription_recents.push(self.transcription.clone());
        self.transcription_recents.push(selection.clone());
        self.normalize_transcription_recents();
        self.transcription = selection;
    }

    pub(crate) fn active_cloud_profile(&self) -> CloudProfileId {
        self.cloud_profile_catalog.active
    }

    /// A recording does not own its transcriber's HTTP snapshot until the
    /// audio is handed off. Don't change its destination in that interval.
    pub(crate) fn check_cloud_switch(&self, to: TranscriptionModelId) -> Result<()> {
        #[cfg(target_os = "macos")]
        let busy = crate::transcription::engine::dictation_busy() || crate::meeting::recording();
        #[cfg(not(target_os = "macos"))]
        let busy = false;
        if Self::cloud_switch_busy(self.transcription.model, to, busy) {
            return Err(eyre!(
                "{}",
                en_zh(
                    "Finish the current dictation or meeting before switching cloud models.",
                    "请先结束当前听写或会议录音，再切换云端模型。",
                )
            ));
        }
        Ok(())
    }

    fn cloud_switch_busy(from: TranscriptionModelId, to: TranscriptionModelId, busy: bool) -> bool {
        busy && (from == TranscriptionModelId::Remote || to == TranscriptionModelId::Remote)
    }

    pub(crate) fn cloud_profiles(&self) -> impl Iterator<Item = (CloudProfileId, &RemoteSettings)> {
        let active = self.active_cloud_profile();
        std::iter::once((active, &self.remote_transcription)).chain(
            self.cloud_profile_catalog
                .parked
                .iter()
                .filter(move |(id, _)| **id != active)
                .map(|(id, profile)| (*id, &profile.settings)),
        )
    }

    pub(crate) fn new_cloud_profile_id(&self) -> Result<CloudProfileId> {
        loop {
            let mut random = [0; 8];
            getrandom::fill(&mut random)
                .map_err(|error| eyre!("could not create cloud profile: {error}"))?;
            let id = CloudProfileId::Saved(u64::from_be_bytes(random));
            if !self.cloud_profiles().any(|(saved, _)| saved == id) {
                return Ok(id);
            }
        }
    }

    pub(crate) fn cloud_profile_language(&self, id: CloudProfileId) -> &str {
        if id == self.active_cloud_profile() {
            std::iter::once(&self.transcription)
                .chain(self.transcription_recents.iter().rev())
                .find(|s| s.model == TranscriptionModelId::Remote)
                .map_or(AUTO_LANGUAGE, |s| s.language.as_str())
        } else {
            self.cloud_profile_catalog
                .parked
                .get(&id)
                .map_or(AUTO_LANGUAGE, |p| p.language.as_str())
        }
    }

    pub(crate) fn cloud_profile_title(settings: &RemoteSettings) -> String {
        match settings.key_account() {
            Some(host) => format!("{} · {host}", settings.model.trim()),
            None => settings.model.trim().to_owned(),
        }
    }

    pub(crate) fn cloud_profile_ready(settings: &RemoteSettings) -> bool {
        settings
            .check(settings.protocol != Protocol::VercelGateway || key::load(settings).is_some())
            .is_ok()
    }

    /// The legacy environment override is process-wide. Never implicitly take
    /// it from one saved provider to another when the person switches profiles.
    pub(crate) fn check_cloud_destination(
        &self,
        id: CloudProfileId,
        target: &RemoteSettings,
    ) -> Result<()> {
        let override_set = std::env::var("HEX_REMOTE_API_KEY")
            .map(zeroize::Zeroizing::new)
            .is_ok_and(|key| !key.trim().is_empty());
        self.check_cloud_destination_with(id, target, override_set)
    }

    fn check_cloud_destination_with(
        &self,
        id: CloudProfileId,
        target: &RemoteSettings,
        override_set: bool,
    ) -> Result<()> {
        if override_set && id != self.active_cloud_profile() {
            let origin = |url: &str| url::Url::parse(url.trim()).ok().map(|u| u.origin());
            if origin(&self.remote_transcription.base_url) != origin(&target.base_url) {
                return Err(eyre!(
                    "{}",
                    en_zh(
                        "Unset HEX_REMOTE_API_KEY and save each server’s key in Keychain before switching servers.",
                        "请先取消 HEX_REMOTE_API_KEY 环境变量，并在钥匙串中为各服务器保存密钥，再切换服务器。",
                    )
                ));
            }
        }
        Ok(())
    }

    /// The active profile is stored exactly once. Park it (including its last
    /// language) before replacing the projected endpoint and model together.
    pub(crate) fn save_cloud_profile(
        &mut self,
        id: CloudProfileId,
        settings: RemoteSettings,
        language: &str,
    ) {
        let old = self.active_cloud_profile();
        let old_language = self.cloud_profile_language(old).to_owned();
        let previous = std::mem::replace(&mut self.remote_transcription, settings);
        if id != old {
            self.cloud_profile_catalog.parked.insert(
                old,
                ParkedProfile {
                    settings: previous,
                    language: old_language,
                },
            );
            self.cloud_profile_catalog.parked.remove(&id);
            self.cloud_profile_catalog.active = id;
        }
        self.remember_transcription(crate::transcription::models::TranscriptionSelection {
            model: TranscriptionModelId::Remote,
            language: language.to_owned(),
        });
    }

    /// Whether `id` is saved and not in use. Dictation always needs the active
    /// one, so it goes only after another takes its place.
    pub(crate) fn can_delete_cloud_profile(&self, id: CloudProfileId) -> bool {
        id != self.active_cloud_profile() && self.cloud_profile_catalog.parked.contains_key(&id)
    }

    pub(crate) fn delete_cloud_profile(&mut self, id: CloudProfileId) {
        if self.can_delete_cloud_profile(id) {
            self.cloud_profile_catalog.parked.remove(&id);
        }
    }

    /// A stale menu is not permission to fall back to another server.
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn select_cloud_profile(&mut self, id: CloudProfileId) -> Result<()> {
        self.check_cloud_switch(TranscriptionModelId::Remote)?;
        let settings = self
            .cloud_profiles()
            .find(|(saved, _)| *saved == id)
            .map(|(_, settings)| settings.clone())
            .ok_or_else(|| {
                eyre!(
                    "{}",
                    en_zh("Cloud profile no longer exists", "找不到云端配置")
                )
            })?;
        self.check_cloud_destination(id, &settings)?;
        if !Self::cloud_profile_ready(&settings) {
            return Err(eyre!(
                "{}",
                en_zh(
                    "Finish setting up this cloud profile",
                    "请先完成这项云端配置"
                )
            ));
        }
        let language = self.cloud_profile_language(id).to_owned();
        self.save_cloud_profile(id, settings, &language);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legacy() -> AppSettings {
        serde_json::from_value(serde_json::json!({
            "transcription": {"model":"remote", "language":"zh"},
            "remote_transcription": {"protocol":"openai", "base_url":"https://legacy.example/v1", "model":"whisper"}
        })).unwrap()
    }

    #[test]
    fn cloud_profile_switch_waits_for_recording_in_either_direction() {
        use TranscriptionModelId::{Remote, WhisperLargeV3Turbo as Local};
        for (from, to) in [(Local, Remote), (Remote, Local), (Remote, Remote)] {
            assert!(AppSettings::cloud_switch_busy(from, to, true));
            assert!(!AppSettings::cloud_switch_busy(from, to, false));
        }
        assert!(!AppSettings::cloud_switch_busy(Local, Local, true));
    }

    #[test]
    fn cloud_profiles_keep_legacy_credentials_identity_and_selection_after_restart() {
        let mut settings = legacy();
        let original = settings.remote_transcription.clone();
        let id = settings.new_cloud_profile_id().unwrap();
        let second = RemoteSettings {
            base_url: "https://second.example/v1".into(),
            ..original.clone()
        };
        assert_eq!(settings.active_cloud_profile(), CloudProfileId::Legacy);
        assert_eq!(settings.cloud_profiles().count(), 1);
        settings.save_cloud_profile(id, second.clone(), "de");
        let mut restarted: AppSettings =
            serde_json::from_slice(&serde_json::to_vec(&settings).unwrap()).unwrap();
        assert_eq!(restarted.active_cloud_profile(), id);
        assert_eq!(restarted.remote_transcription, second);
        assert_eq!(restarted.cloud_profile_language(id), "de");
        assert_eq!(restarted.cloud_profiles().count(), 2);
        restarted
            .select_cloud_profile(CloudProfileId::Legacy)
            .unwrap();
        assert_eq!(restarted.remote_transcription, original);
        assert_eq!(
            restarted.remote_transcription.key_account().as_deref(),
            Some("legacy.example")
        );
        assert_eq!(restarted.transcription.language, "zh");
        // A provider rename changes the displayed label, not its ID or language.
        restarted.select_cloud_profile(id).unwrap();
        let edited = RemoteSettings {
            model: "whisper-v2".into(),
            ..second
        };
        restarted.save_cloud_profile(id, edited.clone(), "auto");
        assert_eq!(restarted.remote_transcription, edited);
        assert_eq!(restarted.active_cloud_profile(), id);
        assert_eq!(restarted.cloud_profiles().count(), 2);
        // Missing and malformed IDs never select another provider.
        let unknown = restarted.new_cloud_profile_id().unwrap();
        let before = restarted.clone();
        assert!(restarted.select_cloud_profile(unknown).is_err());
        assert_eq!(restarted, before);
        assert!("remote-0000".parse::<CloudProfileId>().is_err());
    }

    #[test]
    fn cloud_profiles_keep_the_environment_key_on_its_origin() {
        let settings = legacy();
        let other = CloudProfileId::Saved(1);
        let target = |url: &str| RemoteSettings {
            base_url: url.into(),
            ..settings.remote_transcription.clone()
        };
        assert!(
            settings
                .check_cloud_destination_with(other, &target("https://legacy.example:443/v2"), true)
                .is_ok()
        );
        for url in [
            "https://other.example/v1",
            "http://legacy.example/v1",
            "https://legacy.example:8443/v1",
        ] {
            assert!(
                settings
                    .check_cloud_destination_with(other, &target(url), true)
                    .is_err()
            );
            assert!(
                settings
                    .check_cloud_destination_with(other, &target(url), false)
                    .is_ok()
            );
        }
    }
}
