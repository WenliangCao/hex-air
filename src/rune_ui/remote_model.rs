//! Hex Air's Cloud transcription: General's row and the sheet that sets up
//! the remote speech model (`transcription::remote`). Nothing is saved until
//! Save and use, which also switches dictation to it. The first run opens the
//! same sheet from its cloud-or-local question.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::{El, TextEdit, col, edit_access, el, text};
use rune_kit::{RadioGroup, RadioItem, TextInput};
use zeroize::Zeroizing;

use super::controls::{
    ButtonKind, CardRow, Choice, DEVICE_SELECT_WIDTH, METRICS, ModalWidth, Paint, button,
    button_enabled, icon_row, modal_panel, modal_scroll_body, modal_sheet, note, select_sized,
    setting_row, value_button,
};
use super::{Menu, Modal, Request, Ui};
use crate::app_settings::CloudProfileId;
use crate::desktop::i18n::en_zh;
use crate::transcription::models::{
    self as transcription_models, LANGUAGES, TranscriptionModelId, TranscriptionSelection,
};
use crate::transcription::remote::{self, Protocol, RemoteSettings, RemoteTranscriber, key};

const LANGUAGE_MENU: &str = "remote-language";
const PROFILE_MENU: &str = "cloud-profile";

enum Status {
    Testing(Receiver<Result<(), String>>),
    Works,
    Failed(String),
}

/// What the sheet holds while it is open.
#[derive(Default)]
pub(super) struct RemoteEditor {
    profile: CloudProfileId,
    protocol: Protocol,
    base_url: TextEdit,
    /// A newly typed key; empty keeps the one saved for this server.
    key: TextEdit,
    model: TextEdit,
    language: String,
    status: Option<Status>,
    /// A scene that shows the row: upstream's scenes, and so their goldens,
    /// stay as they are without it.
    preview: bool,
}

impl RemoteEditor {
    fn draft(&self) -> RemoteSettings {
        RemoteSettings {
            protocol: self.protocol,
            base_url: self.base_url.text.trim().to_owned(),
            model: self.model.text.trim().to_owned(),
        }
    }

    fn typed_key(&self) -> Option<Zeroizing<String>> {
        let key = self.key.text.trim();
        (!key.is_empty()).then(|| Zeroizing::new(key.to_owned()))
    }

    /// Switching protocol moves an untouched address to the new one's.
    fn choose_protocol(&mut self, protocol: Protocol) {
        let base_url = self.base_url.text.trim();
        if base_url.is_empty() || base_url == self.protocol.default_base_url() {
            self.base_url = TextEdit::new(protocol.default_base_url().to_owned());
        }
        self.protocol = protocol;
        self.status = None;
    }
}

/// Whether this window offers the remote model.
fn shown(ui: &Ui) -> bool {
    remote::AVAILABLE && ui.live() || ui.remote.preview
}

/// General's row, under Speech model.
pub(super) fn row(ui: &Ui, p: Paint) -> Option<CardRow> {
    shown(ui).then(|| {
        let model = ui.settings.remote_transcription.model.as_str();
        let value = if remote::AVAILABLE && remote::is_configured() && !model.is_empty() {
            model
        } else {
            en_zh("Set up", "去设置")
        };
        icon_row(
            p,
            "remote-transcription",
            &super::icons::CLOUD,
            en_zh("Cloud transcription", "云端转写"),
            Some(en_zh(
                "Use a speech model through your own API",
                "通过你自己的 API 使用云端语音模型",
            )),
            value_button(
                p,
                "remote-transcription-control",
                en_zh("Cloud transcription", "云端转写"),
                value,
                &rune_theme_opencode::icons::CHEVRON_RIGHT,
                open,
            ),
        )
        .into()
    })
}

/// Why the Speech model row can't listen while the remote model is selected
/// but not set up: nothing to download, only the sheet to fill in.
pub(super) fn missing(ui: &Ui, p: Paint) -> Option<(Option<(String, rune::Color)>, El)> {
    (ui.settings.transcription.model == TranscriptionModelId::Remote).then(|| {
        (
            Some((
                en_zh(
                    "Finish setting up cloud transcription",
                    "云端转写还没有设置完成",
                )
                .to_owned(),
                p.danger(),
            )),
            super::lists::row_button(
                p,
                "remote-transcription-set-up",
                en_zh("Set up", "去设置"),
                ButtonKind::Secondary,
                |ui: &mut Ui, _| open(ui),
            ),
        )
    })
}

pub(super) fn open(ui: &mut Ui) {
    ui.open_modal(Modal::Remote);
    let active = ui.settings.active_cloud_profile();
    edit_profile(ui, active);
}

fn edit_profile(ui: &mut Ui, id: CloudProfileId) {
    let saved = ui
        .settings
        .cloud_profiles()
        .find(|(saved, _)| *saved == id)
        .map(|(_, settings)| settings.clone())
        .unwrap_or_default();
    ui.remote = RemoteEditor {
        profile: id,
        protocol: saved.protocol,
        base_url: TextEdit::new(saved.base_url),
        key: TextEdit::default(),
        model: TextEdit::new(saved.model),
        language: ui.settings.cloud_profile_language(id).to_owned(),
        status: None,
        preview: ui.remote.preview,
    };
}

pub(super) fn close(ui: &mut Ui) {
    ui.close_modal_if(Modal::Remote);
}

pub(super) fn on_close(ui: &mut Ui) {
    if is_menu(ui.open) {
        ui.open = None;
    }
    ui.remote.key = TextEdit::default();
    ui.remote.status = None;
}

pub(super) fn is_menu(menu: Option<Menu>) -> bool {
    matches!(menu, Some(Menu::Pick(LANGUAGE_MENU | PROFILE_MENU)))
}

/// A failure without the prefix the HUD needs: the sheet says whose it is.
fn fail(ui: &mut Ui, error: &str) {
    ui.remote.status = Some(Status::Failed(remote::reason(error).to_owned()));
}

/// Sends a second of silence with what the sheet holds, saving nothing.
fn test(ui: &mut Ui) {
    if !ui.live() {
        return;
    }
    let settings = ui.remote.draft();
    let typed = ui.remote.typed_key();
    if typed.is_none()
        && let Err(error) = ui
            .settings
            .check_cloud_destination(ui.remote.profile, &settings)
    {
        return fail(ui, &error.to_string());
    }
    let key = typed.or_else(|| key::load(&settings));
    let mut transcriber = match RemoteTranscriber::new(settings, key, &ui.remote.language) {
        Ok(transcriber) => transcriber,
        Err(error) => return fail(ui, &error.to_string()),
    };
    let (sender, receiver) = channel();
    let waker = ui.modes.waker.clone();
    std::thread::spawn(move || {
        let _ = sender.send(transcriber.test().map_err(|error| error.to_string()));
        if let Some(waker) = waker {
            waker();
        }
    });
    ui.remote.status = Some(Status::Testing(receiver));
}

/// The test's answer since the last call; true when the sheet changed.
pub(super) fn poll(ui: &mut Ui) -> bool {
    let Some(Status::Testing(receiver)) = &ui.remote.status else {
        return false;
    };
    match receiver.try_recv() {
        Ok(Ok(())) => ui.remote.status = Some(Status::Works),
        Ok(Err(error)) => fail(ui, &error),
        Err(TryRecvError::Empty) => return false,
        Err(TryRecvError::Disconnected) => ui.remote.status = None,
    }
    true
}

/// Saves the server and its key, then switches dictation to it.
fn save(ui: &mut Ui) {
    if let Err(error) = ui.settings.check_cloud_switch(TranscriptionModelId::Remote) {
        return fail(ui, &error.to_string());
    }
    let settings = ui.remote.draft();
    if let Err(error) = ui
        .settings
        .check_cloud_destination(ui.remote.profile, &settings)
    {
        return fail(ui, &error.to_string());
    }
    let typed = ui.remote.typed_key();
    let has_key = typed.is_some() || key::load(&settings).is_some();
    if let Err(error) = settings.check(has_key) {
        return fail(ui, &error.to_string());
    }
    if let Some(typed) = typed
        && let Err(error) = key::save(&settings, &typed)
    {
        return fail(ui, &format!("{error:#}"));
    }
    let profile = ui.remote.profile;
    let language = ui.remote.language.clone();
    if !ui.update(|saved| saved.save_cloud_profile(profile, settings, &language)) {
        let error = ui.error.clone().unwrap_or_default();
        return fail(ui, &error);
    }
    // The preparation below reads them before the host may have applied them.
    remote::apply(&ui.settings.remote_transcription);
    let selection = TranscriptionSelection {
        model: TranscriptionModelId::Remote,
        language,
    };
    super::onboarding_kit::live::use_remote(ui, &selection);
    ui.send(Request::ChooseModel {
        model: selection.model,
        language: selection.language,
    });
    close(ui);
}

/// A labelled control, the label over it.
fn field(p: Paint, key: &str, label: &str, control: El) -> El {
    col()
        .key(key)
        .px(METRICS.row_px)
        .gap(METRICS.label_gap)
        .child(
            text(label)
                .key("label")
                .font(p.label())
                .color(p.muted())
                .a11y_hidden(),
        )
        .child(control)
}

fn protocols(ui: &Ui, p: Paint) -> El {
    let item = |label: &str, protocol: Protocol| {
        RadioItem::new(label, ui.remote.protocol == protocol)
            .on_select(move |ui: &mut Ui| ui.remote.choose_protocol(protocol))
    };
    let label = en_zh("API protocol", "API 协议");
    field(
        p,
        "remote-protocol",
        label,
        RadioGroup::new()
            .item(item("OpenAI Compatible", Protocol::OpenAi))
            .item(item("Vercel AI Gateway", Protocol::VercelGateway))
            .build(p.k)
            .label(label),
    )
}

/// Each choice carries its profile's ID: two profiles can even have the same
/// model and host.
fn profile_picker(ui: &Ui, p: Paint, menus: &mut Vec<El>) -> El {
    let mut profiles: Vec<_> = ui.settings.cloud_profiles().collect();
    profiles.sort_by_key(|(id, _)| *id);
    let add = en_zh("Add profile…", "添加配置…");
    let mut current = add.to_owned();
    let mut choices = Vec::new();
    for (id, settings) in profiles {
        let selected = id == ui.remote.profile;
        let model = settings.model.trim().to_owned();
        if selected {
            current.clone_from(&model);
        }
        choices.push(Choice {
            label: model,
            detail: settings.key_account(),
            selected,
            choose: Box::new(move |ui| {
                ui.open = None;
                edit_profile(ui, id);
            }),
        });
    }
    choices.push(Choice {
        label: add.to_owned(),
        detail: None,
        selected: false,
        choose: Box::new(|ui| {
            ui.open = None;
            match ui.settings.new_cloud_profile_id() {
                Ok(id) => edit_profile(ui, id),
                Err(error) => fail(ui, &error.to_string()),
            }
        }),
    });
    let name = en_zh("Cloud profile", "云端配置");
    let menu = Menu::Pick(PROFILE_MENU);
    let picker = select_sized(
        p,
        PROFILE_MENU,
        name,
        &current,
        None,
        ui.open == Some(menu),
        choices,
        move |ui| super::settings::toggle_menu(ui, menu),
        menus,
        DEVICE_SELECT_WIDTH,
    );
    setting_row(p, "cloud-profile-row", name, None, picker)
}

/// Deletes the profile the sheet shows and goes back to the one in use. Its
/// server's key stays in the Keychain, so adding it again needs no new key.
fn delete(ui: &mut Ui) {
    let id = ui.remote.profile;
    if !ui.update(|saved| saved.delete_cloud_profile(id)) {
        let error = ui.error.clone().unwrap_or_default();
        return fail(ui, &error);
    }
    let active = ui.settings.active_cloud_profile();
    edit_profile(ui, active);
}

/// The sheet, then its open pickers above it.
pub(super) fn modal(ui: &Ui, p: Paint) -> Vec<El> {
    let editor = &ui.remote;
    let base_url = en_zh("Base URL", "Base URL");
    let api_key = en_zh("API key", "API 密钥");
    let model = en_zh("Model ID", "模型 ID");
    let has_saved_key = ui.live() && key::load(&editor.draft()).is_some();

    let codes: Vec<&'static str> = LANGUAGES.iter().map(|(code, _)| *code).collect();
    let codes = transcription_models::menu_order(&codes);
    let selected = codes
        .iter()
        .position(|code| *code == editor.language)
        .unwrap_or(0);
    let labels = codes
        .iter()
        .map(|code| transcription_models::language_name(code))
        .collect();
    let mut menus = Vec::new();
    let language = super::general::pick_select(
        ui,
        p,
        LANGUAGE_MENU,
        en_zh("Language", "语言"),
        labels,
        selected,
        move |ui, index| {
            if let Some(code) = codes.get(index) {
                ui.remote.language = (*code).to_owned();
            }
        },
        &mut menus,
    );

    let mut body = vec![
        profile_picker(ui, p, &mut menus),
        protocols(ui, p),
        field(
            p,
            "remote-base-url",
            base_url,
            TextInput::new(&editor.base_url)
                .label(base_url)
                .placeholder(editor.protocol.default_base_url())
                .width(None)
                .on_edit(edit_access(|ui: &mut Ui| &mut ui.remote.base_url))
                .build(p.k),
        ),
        field(
            p,
            "remote-api-key",
            api_key,
            TextInput::new(&editor.key)
                .secure()
                .label(api_key)
                .placeholder(if has_saved_key {
                    en_zh("Saved in Keychain", "已保存在钥匙串")
                } else {
                    en_zh("Paste your API key", "粘贴你的 API 密钥")
                })
                .width(None)
                .on_edit(edit_access(|ui: &mut Ui| &mut ui.remote.key))
                .build(p.k),
        ),
        field(
            p,
            "remote-model",
            model,
            TextInput::new(&editor.model)
                .label(model)
                .placeholder("microsoft/mai-transcribe-2.5")
                .width(None)
                .on_edit(edit_access(|ui: &mut Ui| &mut ui.remote.model))
                .build(p.k),
        ),
        setting_row(
            p,
            "remote-language-row",
            en_zh("Language", "语言"),
            Some(en_zh(
                "Auto-detect suits speech that mixes languages",
                "中英混说请用自动检测",
            )),
            language,
        ),
    ];
    let (status, color) = match &editor.status {
        None => (
            en_zh(
                "Dictation and meeting audio goes to this server. The key stays in your Keychain.",
                "听写和会议的音频会发送到这个服务器，密钥只保存在钥匙串。",
            ),
            p.muted(),
        ),
        Some(Status::Testing(_)) => (en_zh("Testing…", "正在测试…"), p.muted()),
        Some(Status::Works) => (en_zh("It works", "连接正常"), p.success()),
        Some(Status::Failed(error)) => (error.as_str(), p.danger()),
    };
    body.push(note("remote-status", status, color));

    let mut footer = vec![button_enabled(
        p,
        "remote-test",
        en_zh("Test", "测试连接"),
        ButtonKind::Secondary,
        !matches!(editor.status, Some(Status::Testing(_))),
        |ui: &mut Ui, _| test(ui),
    )];
    if ui.settings.can_delete_cloud_profile(editor.profile) {
        footer.push(button(
            p,
            "remote-delete",
            en_zh("Delete", "删除"),
            ButtonKind::Secondary,
            |ui: &mut Ui, _| delete(ui),
        ));
    }
    footer.extend([
        el().key("spacer").grow(1.0),
        button(
            p,
            "remote-cancel",
            en_zh("Cancel", "取消"),
            ButtonKind::Secondary,
            |ui: &mut Ui, _| close(ui),
        ),
        button(
            p,
            "remote-save",
            en_zh("Save and use", "保存并使用"),
            ButtonKind::Primary,
            |ui: &mut Ui, _| save(ui),
        )
        .default_button(),
    ]);
    let panel = modal_panel(
        p,
        "remote-transcription-sheet",
        en_zh("Cloud transcription", "云端转写"),
        ModalWidth::Narrow,
        vec![modal_scroll_body(p, "cloud-profile-body", body)],
        footer,
    );
    let mut layers = Vec::from(modal_sheet(p, "remote", panel, close));
    layers.extend(menus);
    layers
}

/// The row in General, or the sheet over it.
pub(super) fn fixture(ui: &mut Ui, sheet: bool) {
    ui.remote.preview = true;
    if sheet {
        open(ui);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cloud_profile_editor_adds_edits_and_cancels_without_overwriting_other_models() {
        let mut ui = Ui::fixture_base();
        open(&mut ui);
        ui.remote.choose_protocol(Protocol::OpenAi);
        ui.remote.base_url = TextEdit::new("https://first.example/v1".to_owned());
        ui.remote.model = TextEdit::new("first".to_owned());
        save(&mut ui);
        open(&mut ui);
        let second = ui.settings.new_cloud_profile_id().unwrap();
        edit_profile(&mut ui, second);
        ui.remote.choose_protocol(Protocol::OpenAi);
        ui.remote.base_url = TextEdit::new("https://second.example/v1".to_owned());
        ui.remote.model = TextEdit::new("second".to_owned());
        save(&mut ui);
        assert_eq!(ui.settings.cloud_profiles().count(), 2);
        assert_eq!(ui.settings.active_cloud_profile(), second);
        open(&mut ui);
        assert_eq!(ui.remote.model.text, "second");
        ui.remote.key = TextEdit::new("discarded draft".to_owned());
        edit_profile(&mut ui, CloudProfileId::Legacy);
        assert!(ui.remote.typed_key().is_none());
        assert_eq!(ui.remote.model.text, "first");
        ui.remote.model = TextEdit::new("not saved".to_owned());
        close(&mut ui);
        assert_eq!(ui.settings.active_cloud_profile(), second);
        assert_eq!(ui.settings.remote_transcription.model, "second");
        assert!(
            ui.settings
                .cloud_profiles()
                .any(|(id, model)| id == CloudProfileId::Legacy && model.model == "first")
        );
    }

    #[test]
    fn deleting_a_profile_leaves_the_one_in_use_alone() {
        let mut ui = Ui::fixture_base();
        open(&mut ui);
        let first = ui.remote.profile;
        let second = ui.settings.new_cloud_profile_id().unwrap();
        edit_profile(&mut ui, second);
        assert!(!ui.settings.can_delete_cloud_profile(second), "not saved");
        ui.remote.choose_protocol(Protocol::OpenAi);
        ui.remote.model = TextEdit::new("second".to_owned());
        save(&mut ui);
        assert!(!ui.settings.can_delete_cloud_profile(second), "in use");
        open(&mut ui);
        delete(&mut ui);
        assert_eq!(ui.settings.cloud_profiles().count(), 2);

        edit_profile(&mut ui, first);
        assert!(ui.settings.can_delete_cloud_profile(first));
        delete(&mut ui);
        let left: Vec<_> = ui.settings.cloud_profiles().map(|(id, _)| id).collect();
        assert_eq!(left, [second]);
        assert_eq!(ui.remote.profile, second);
        assert_eq!(ui.settings.remote_transcription.model, "second");
    }

    #[test]
    fn switching_protocol_keeps_an_address_the_person_typed() {
        let mut editor = RemoteEditor {
            base_url: TextEdit::new(Protocol::VercelGateway.default_base_url().to_owned()),
            protocol: Protocol::VercelGateway,
            ..Default::default()
        };
        editor.choose_protocol(Protocol::OpenAi);
        assert_eq!(
            editor.base_url.text,
            Protocol::OpenAi.default_base_url().to_owned()
        );
        editor.base_url = TextEdit::new("https://asr.example.com/v1".to_owned());
        editor.choose_protocol(Protocol::VercelGateway);
        assert_eq!(
            editor.base_url.text,
            "https://asr.example.com/v1".to_owned()
        );
    }

    #[test]
    fn coming_back_to_the_window_keeps_what_the_sheet_holds() {
        let mut ui = Ui::fixture_base();
        open(&mut ui);
        ui.remote.key = TextEdit::new("typed".to_owned());
        let tx = &mut rune::Tx::default();
        super::super::show(&mut ui, super::super::Destination::Settings, tx);
        assert!(ui.is_modal(Modal::Remote));
        assert_eq!(
            ui.remote.typed_key().as_deref().map(String::as_str),
            Some("typed")
        );
        super::super::show(&mut ui, super::super::Destination::History, tx);
        assert!(ui.remote.typed_key().is_none());
    }
}
