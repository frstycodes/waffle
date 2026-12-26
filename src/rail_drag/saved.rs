// Your folders and the rail's order as Discord syncs them (settings-proto field 14).
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui_kit::Context;
use serde_json::json;

use crate::{
    Waffle,
    discord::{Folder, Method},
    favorites::{
        SETTINGS_PATH,
        wire::{self, Value},
    },
};

const GUILD_FOLDERS: u64 = 14;
const FAILED: &str = "Something went wrong while trying to save your server folder. Please try again later.";

impl Waffle {
    // Shown at once, and put back if Discord refuses them.
    pub(crate) fn save_folders(&mut self, folders: Vec<Folder>, cx: &mut Context<Self>) {
        let before = std::mem::replace(&mut self.folders, folders.clone());
        cx.notify(); // lint-allow(global-notify): folders show in the rail and in the server menus, and the root draws the landing ghost
        let Some(client) = self.client.clone().filter(|_| before != folders) else { return };
        let settings = STANDARD.encode(encode(&folders));
        cx.spawn(async move |this, cx| {
            let Err(error) = client.call(Method::PATCH, SETTINGS_PATH.to_owned(), Some(json!({ "settings": settings }))).await else { return };
            eprintln!("[folders] saving: {error}");
            this.update(cx, |this, cx| {
                // A later move stands: it carries this one, and saves or fails on its own.
                if this.folders == folders {
                    this.folders = before;
                    cx.notify(); // lint-allow(global-notify): folders show in the rail and in the server menus
                }
                this.show_failure(FAILED, cx);
            })
            .ok();
        })
        // lint-allow(detached-task): ends when Discord answers the save, and holds only a WeakEntity.
        .detach();
    }

    // Folders arranged elsewhere, or the first read of them. Says whether anything moved.
    pub(crate) fn apply_folders(&mut self, settings: &[u8]) -> bool {
        // An account that never arranged its rail has the section empty or missing: READY's order stands.
        let Some(folders) = decode(settings).filter(|f| !f.is_empty() && *f != self.folders) else { return false };
        self.folders = folders;
        true
    }
}

fn encode(folders: &[Folder]) -> Vec<u8> {
    let ids = |ids: &mut dyn Iterator<Item = &String>| ids.filter_map(|id| id.parse::<u64>().ok()).flat_map(u64::to_le_bytes).collect::<Vec<u8>>();
    let mut section = Vec::new();
    for folder in folders {
        let mut out = Vec::new();
        wire::put_bytes(&mut out, 1, &ids(&mut folder.guild_ids.iter()));
        if let Ok(id) = folder.id.parse::<i64>() {
            wire::put_bytes(&mut out, 2, &wire::wrap(id as u64));
        }
        if let Some(name) = &folder.name {
            let mut value = Vec::new();
            wire::put_bytes(&mut value, 1, name.as_bytes());
            wire::put_bytes(&mut out, 3, &value);
        }
        if let Some(color) = folder.color {
            wire::put_bytes(&mut out, 4, &wire::wrap(color.into()));
        }
        wire::put_bytes(&mut section, 1, &out);
    }
    wire::put_bytes(&mut section, 2, &ids(&mut folders.iter().flat_map(|f| &f.guild_ids)));
    let mut settings = Vec::new();
    wire::put_bytes(&mut settings, GUILD_FOLDERS, &section);
    settings
}

// None when the settings carry no folders, or can't be read.
fn decode(settings: &[u8]) -> Option<Vec<Folder>> {
    let section = wire::fields(settings)?.into_iter().rev().find_map(|f| match f.value {
        Value::Bytes(bytes) if f.number == GUILD_FOLDERS => Some(bytes),
        _ => None,
    })?;
    let folders = wire::fields(section)?.into_iter().filter(|f| f.number == 1);
    folders.map(|f| if let Value::Bytes(bytes) = f.value { folder(bytes) } else { None }).collect()
}

fn folder(bytes: &[u8]) -> Option<Folder> {
    let mut folder = Folder::default();
    for field in wire::fields(bytes)? {
        match (field.number, field.value) {
            (1, Value::Bytes(ids)) => folder.guild_ids.extend(ids.as_chunks::<8>().0.iter().map(|id| u64::from_le_bytes(*id).to_string())),
            (1, Value::Fixed64(id)) => folder.guild_ids.push(id.to_string()),
            (2, Value::Bytes(id)) => folder.id = (wire::wrapped(id)? as i64).to_string(),
            (3, Value::Bytes(name)) => {
                folder.name = wire::fields(name)?.into_iter().find_map(|f| match f.value {
                    Value::Bytes(text) if !text.is_empty() => Some(String::from_utf8_lossy(text).into_owned()),
                    _ => None,
                })
            }
            (4, Value::Bytes(color)) => folder.color = u32::try_from(wire::wrapped(color)?).ok(),
            _ => {}
        }
    }
    Some(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_read_back_as_written() {
        let folders = vec![
            Folder { id: String::new(), name: None, color: None, guild_ids: vec!["5".into()] },
            Folder { id: "9".into(), name: Some("Games".into()), color: Some(0xEFA831), guild_ids: vec!["6".into(), "81384788765712384".into()] },
        ];
        assert_eq!(decode(&encode(&folders)), Some(folders));
        assert_eq!(decode(&[0x0a, 2, 0x08, 1]), None, "settings with no folders in them");
    }
}
