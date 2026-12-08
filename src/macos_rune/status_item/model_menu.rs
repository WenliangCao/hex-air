//! Speech Model ▸ lists the models the runtime publishes, not just the built-in catalog.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, sel};
use objc2_app_kit::{NSMenu, NSMenuItem};
use objc2_foundation::NSString;

use super::{StatusItemAction, StatusItemTarget, action_item};
use crate::app_settings::CloudProfileId;
use crate::desktop::tray_menu::ModelMenuEntry;
use crate::transcription::models::TranscriptionModelId;

pub(super) fn action(value: Option<&AnyObject>) -> Option<StatusItemAction> {
    let wire = value?.downcast_ref::<NSString>()?.to_string();
    if let Ok(profile) = wire.parse::<CloudProfileId>() {
        Some(StatusItemAction::SelectCloudProfile(profile))
    } else {
        wire.parse().ok().map(StatusItemAction::SelectModel)
    }
}

type Identity = (TranscriptionModelId, Option<CloudProfileId>);

pub(super) struct Rows {
    menu: Retained<NSMenu>,
    items: Vec<(Identity, Retained<NSMenuItem>)>,
}

impl Rows {
    pub(super) fn new(menu: Retained<NSMenu>) -> Self {
        Self {
            menu,
            items: Vec::new(),
        }
    }

    pub(super) fn refresh(&mut self, entries: &[ModelMenuEntry], target: &StatusItemTarget) {
        let menu = &self.menu;
        reconcile(
            &mut self.items,
            entries,
            |row| menu.removeItem(&row),
            |index, entry| {
                let item = action_item(target, &entry.title, sel!(selectModel:), target.mtm());
                // SAFETY: NSString is an immutable NSObject, retained by the menu item.
                // The action recovers the ID from this item, never from a list index.
                unsafe { item.setRepresentedObject(Some(&NSString::from_str(&entry.wire_id()))) };
                menu.insertItem_atIndex(&item, index as isize);
                item
            },
        );
        for ((_, item), entry) in self.items.iter().zip(entries) {
            item.setTitle(&NSString::from_str(&entry.title));
            item.setState(if entry.selected { 1 } else { 0 });
            item.setEnabled(entry.enabled);
        }
    }
}

// Only replace our dynamic prefix when its identities or order change. A title,
// checkmark, or preparation update doesn't need to disturb an open submenu.
fn reconcile<T>(
    items: &mut Vec<(Identity, T)>,
    entries: &[ModelMenuEntry],
    mut remove: impl FnMut(T),
    mut insert: impl FnMut(usize, &ModelMenuEntry) -> T,
) {
    if items
        .iter()
        .map(|(id, _)| *id)
        .eq(entries.iter().map(|e| (e.model, e.profile)))
    {
        return;
    }
    for (_, item) in items.drain(..) {
        remove(item);
    }
    items.extend(
        entries
            .iter()
            .enumerate()
            .map(|(i, e)| ((e.model, e.profile), insert(i, e))),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn rows_follow_the_published_models_and_leave_manage_in_place() {
        let entry = |id: &str| ModelMenuEntry {
            model: TranscriptionModelId::Remote,
            profile: Some(id.parse().unwrap()),
            title: "Same display name".into(),
            selected: false,
            enabled: true,
        };
        let first = entry("remote");
        let second = entry("remote-1234567890abcdef");
        let menu = RefCell::new(vec!["Manage models".to_owned()]);
        let mut items = Vec::new();
        let mut refresh = |entries: &[ModelMenuEntry]| {
            reconcile(
                &mut items,
                entries,
                |old| menu.borrow_mut().retain(|id| id != &old),
                |index, entry| {
                    let id = entry.wire_id().into_owned();
                    menu.borrow_mut().insert(index, id.clone());
                    id
                },
            );
            menu.borrow().clone()
        };
        assert_eq!(refresh(&[]), ["Manage models"]);
        assert_eq!(
            refresh(std::slice::from_ref(&first)),
            ["remote", "Manage models"]
        );
        assert_eq!(
            refresh(&[second.clone(), first.clone()]),
            ["remote-1234567890abcdef", "remote", "Manage models"]
        );
        assert_eq!(
            refresh(&[first, second.clone()]),
            ["remote", "remote-1234567890abcdef", "Manage models"]
        );
        assert_eq!(
            refresh(&[second]),
            ["remote-1234567890abcdef", "Manage models"]
        );
        assert_eq!(refresh(&[]), ["Manage models"]);
    }

    #[test]
    fn pick_uses_the_items_stable_id_not_a_catalog_index_or_display_name() {
        for wire in ["remote", "remote-1234567890abcdef"] {
            assert_eq!(
                action(Some(&NSString::from_str(wire))),
                Some(StatusItemAction::SelectCloudProfile(wire.parse().unwrap()))
            );
        }
        for wire in ["custom-0011223344556677", "parakeet_v2"] {
            assert_eq!(
                action(Some(&NSString::from_str(wire))),
                Some(StatusItemAction::SelectModel(wire.parse().unwrap()))
            );
        }
        assert_eq!(action(Some(&NSString::from_str("Same display name"))), None);
        assert_eq!(action(None), None);
    }
}
