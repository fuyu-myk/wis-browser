//! Reading saved JSON that this build only partly understands, as when an
//! older Wis opens a profile a newer one wrote.

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{Map, Value};
use wis_core::{AccentColor, TabFolder, UserSettings};

use crate::error::{StorageError, StorageResult};

/// How a saved field that does not read may fall back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Fallback {
    /// To the default's value, whole.
    Default,
    /// A map keeps the entries that read; a group of fields keeps each field
    /// that reads and the default's value for the rest.
    Entries,
}

/// The settings that may fall back, as nothing about privacy rests on them.
/// Any other setting that does not read fails the load.
const SETTINGS_FALLBACKS: &[(&str, Fallback)] = &[
    ("layout", Fallback::Default),
    ("top_tabs_rail_side", Fallback::Default),
    ("top_tabs_max_expanded_folders", Fallback::Default),
    ("theme", Fallback::Default),
    ("accent", Fallback::Default),
    ("glass_enabled", Fallback::Default),
    ("sidebar_collapsible", Fallback::Default),
    ("focus_mode", Fallback::Default),
    ("launchpad_pet", Fallback::Default),
    ("compact", Fallback::Default),
    ("url_bar_focus_glow", Fallback::Default),
    ("week_start", Fallback::Default),
    ("canvas_theme", Fallback::Default),
    ("autoplay_policy", Fallback::Default),
    ("autoplay_site_overrides", Fallback::Entries),
    ("default_zoom_percent", Fallback::Default),
    ("zoom_site_overrides", Fallback::Entries),
    ("video_popout_enabled", Fallback::Default),
    ("keybindings", Fallback::Entries),
    ("builtin_search_keywords", Fallback::Entries),
    ("widget_panel_limit_enabled", Fallback::Default),
    ("widget_panel_limit", Fallback::Default),
    ("widget_keep_loaded", Fallback::Default),
    ("widget_sleep_minutes", Fallback::Default),
    ("widget_memory_cap_enabled", Fallback::Default),
    ("widget_memory_cap_mb", Fallback::Default),
    ("tab_sleep_enabled", Fallback::Default),
    ("tab_sleep_minutes", Fallback::Default),
    ("active_theme", Fallback::Default),
    ("motion", Fallback::Default),
    ("design", Fallback::Entries),
    ("ai", Fallback::Default),
];

/// Decodes `json` as `T`, keeping every part that reads. A field that does
/// not read falls back as `fallback` allows, or fails the value; so does a
/// field without a fallback that was not saved and has no serde default.
/// Returns what fell back, naming the fields of a group.
pub(super) fn salvage<T>(
    json: &str,
    fallback: &dyn Fn(&str) -> Option<Fallback>,
) -> StorageResult<(T, Vec<String>)>
where
    T: Serialize + DeserializeOwned + Default,
{
    if let Ok(value) = serde_json::from_str(json) {
        return Ok((value, Vec::new()));
    }

    let Value::Object(stored) = serde_json::from_str(json)? else {
        return Err(unreadable("the saved value"));
    };
    let mut doc = serde_json::to_value(T::default())?;
    let Some(defaults) = doc.as_object().cloned() else {
        return Err(unreadable("the default value"));
    };
    let fits = |doc: &Value| T::deserialize(doc).is_ok();

    for key in defaults.keys() {
        if stored.contains_key(key) || fallback(key).is_some() {
            continue;
        }

        let previous = put(&mut doc, key, None);
        if !fits(&doc) {
            put(&mut doc, key, previous);
            return Err(unreadable(key));
        }
    }

    let mut fell_back = Vec::new();
    for (key, value) in stored {
        let previous = put(&mut doc, &key, Some(value.clone()));
        if fits(&doc) {
            continue;
        }

        put(&mut doc, &key, previous);
        match (fallback(&key), value) {
            (None, _) => return Err(unreadable(&key)),
            (Some(Fallback::Entries), Value::Object(entries)) => {
                take_entries(&mut doc, &key, entries, &fits, &mut fell_back)
            }
            (Some(_), _) => fell_back.push(key),
        }
    }

    let value = T::deserialize(&doc).map_err(|_| unreadable("the saved value"))?;
    Ok((value, fell_back))
}

/// A map starts empty and keeps each entry that reads; a group of fields
/// starts from the default and keeps each field that reads.
fn take_entries(
    doc: &mut Value,
    key: &str,
    entries: Map<String, Value>,
    fits: &dyn Fn(&Value) -> bool,
    fell_back: &mut Vec<String>,
) {
    let previous = put(doc, key, Some(Value::Object(Map::new())));
    if !fits(doc) {
        put(doc, key, previous.clone());
    }
    if !matches!(doc.get(key), Some(Value::Object(_))) {
        fell_back.push(key.to_string());
        return;
    }

    let mut dropped = 0;
    for (entry, value) in entries {
        let before = group(doc, key).and_then(|g| g.insert(entry.clone(), value));
        if fits(doc) {
            continue;
        }

        if let Some(g) = group(doc, key) {
            match before {
                Some(old) => g.insert(entry.clone(), old),
                None => g.remove(&entry),
            };
        }
        if previous.as_ref().is_some_and(|d| d.get(&entry).is_some()) {
            fell_back.push(format!("{key}.{entry}"));
        } else {
            dropped += 1;
        }
    }

    if dropped > 0 {
        let noun = if dropped == 1 { "entry" } else { "entries" };
        fell_back.push(format!("{key} ({dropped} {noun})"));
    }
    if !fits(doc) {
        put(doc, key, previous);
        fell_back.push(key.to_string());
    }
}

fn group<'a>(doc: &'a mut Value, key: &str) -> Option<&'a mut Map<String, Value>> {
    doc.get_mut(key)?.as_object_mut()
}

/// Sets `key` in the object `doc` (removes it for `None`), returning what was there.
fn put(doc: &mut Value, key: &str, value: Option<Value>) -> Option<Value> {
    let map = doc.as_object_mut()?;
    match value {
        Some(value) => map.insert(key.to_string(), value),
        None => map.remove(key),
    }
}

fn unreadable(what: &str) -> StorageError {
    StorageError::DataCorruption(format!("{what} did not read"))
}

/// The saved settings, keeping every value this build reads and may fall back on.
pub(super) fn settings(json: &str) -> StorageResult<UserSettings> {
    let rule = |key: &str| {
        SETTINGS_FALLBACKS
            .iter()
            .find(|(name, _)| *name == key)
            .map(|(_, rule)| *rule)
    };
    let (settings, fell_back) = salvage(json, &rule).map_err(|err| match err {
        StorageError::DataCorruption(what) => {
            StorageError::DataCorruption(format!("settings: {what}"))
        }
        other => other,
    })?;
    for path in fell_back {
        tracing::warn!("storage: setting {path} did not read; default used");
    }
    Ok(settings)
}

/// A workspace's folders. A folder whose colour this build lacks takes the
/// default colour; any other folder that does not read fails the load.
pub(super) fn folders(json: &str, workspace: &str) -> StorageResult<Vec<TabFolder>> {
    if let Ok(folders) = serde_json::from_str(json) {
        return Ok(folders);
    }
    let stored: Vec<Value> = serde_json::from_str(json)?;
    stored
        .into_iter()
        .map(|mut folder| {
            if let Some(accent) = folder
                .get_mut("accent")
                .filter(|accent| AccentColor::deserialize(&**accent).is_err())
            {
                tracing::warn!(
                    "storage: a folder colour in workspace {workspace} did not read; default used"
                );
                *accent = serde_json::to_value(AccentColor::default())?;
            }
            TabFolder::deserialize(&folder)
                .map_err(|_| unreadable(&format!("a folder in workspace {workspace}")))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use rusqlite::{params, Connection};
    use wis_core::{AiSettings, BrowserState, KeyAction, LayoutMode};

    use super::*;

    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    #[serde(rename_all = "snake_case")]
    enum Shade {
        #[default]
        Light,
        Dark,
    }

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Inner {
        shade: Shade,
        size: u32,
    }

    #[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
    struct Saved {
        shade: Shade,
        size: u32,
        keys: HashMap<Shade, String>,
        inner: Inner,
        #[serde(default)]
        list: Vec<Shade>,
        guarded: Shade,
    }

    fn read(json: &str) -> StorageResult<(Saved, Vec<String>)> {
        let rule = |key: &str| match key {
            "shade" | "size" => Some(Fallback::Default),
            "keys" | "inner" => Some(Fallback::Entries),
            _ => None,
        };
        salvage(json, &rule).map(|(saved, mut fell_back)| {
            fell_back.sort();
            (saved, fell_back)
        })
    }

    #[test]
    fn a_readable_value_reads_as_it_is() {
        let saved = Saved {
            shade: Shade::Dark,
            size: 4,
            keys: HashMap::from([(Shade::Dark, "d".into())]),
            inner: Inner {
                shade: Shade::Dark,
                size: 2,
            },
            list: vec![Shade::Dark],
            guarded: Shade::Dark,
        };
        let json = serde_json::to_string(&saved).unwrap();
        assert_eq!(read(&json).unwrap(), (saved, vec![]));
    }

    #[test]
    fn a_field_that_may_fall_back_takes_the_default_and_the_rest_stays() {
        let (saved, fell_back) = read(r#"{"shade":"dusk","size":7,"guarded":"dark"}"#).unwrap();
        assert_eq!(saved.shade, Shade::Light);
        assert_eq!(saved.size, 7);
        assert_eq!(saved.guarded, Shade::Dark);
        assert_eq!(fell_back, ["shade"]);
    }

    #[test]
    fn a_map_keeps_the_entries_that_read_and_only_counts_the_rest() {
        let (saved, fell_back) =
            read(r#"{"shade":"dusk","guarded":"dark","keys":{"dark":"d","dusk":"x"}}"#).unwrap();
        assert_eq!(saved.keys, HashMap::from([(Shade::Dark, "d".to_string())]));
        assert_eq!(fell_back, ["keys (1 entry)", "shade"]);
    }

    #[test]
    fn a_group_is_read_field_by_field() {
        let (saved, fell_back) =
            read(r#"{"guarded":"dark","inner":{"shade":"dusk","size":3}}"#).unwrap();
        assert_eq!(
            saved.inner,
            Inner {
                shade: Shade::Light,
                size: 3
            }
        );
        assert_eq!(fell_back, ["inner.shade"]);
    }

    #[test]
    fn a_field_without_a_fallback_that_does_not_read_fails_the_whole_value() {
        let list = read(r#"{"guarded":"dark","list":["dark","dusk"]}"#).unwrap_err();
        assert!(list.to_string().contains("list"), "{list}");
        let guarded = read(r#"{"guarded":"dusk"}"#).unwrap_err();
        assert!(guarded.to_string().contains("guarded"), "{guarded}");
    }

    #[test]
    fn a_missing_field_needs_a_fallback_or_its_own_default() {
        let (saved, fell_back) = read(r#"{"shade":"dark","guarded":"dark","comet":1}"#).unwrap();
        assert_eq!(
            saved,
            Saved {
                shade: Shade::Dark,
                guarded: Shade::Dark,
                ..Saved::default()
            }
        );
        assert!(fell_back.is_empty());
        let missing = read(r#"{"shade":"dusk"}"#).unwrap_err();
        assert!(missing.to_string().contains("guarded"), "{missing}");
    }

    #[test]
    fn text_that_is_not_an_object_fails() {
        assert!(read("{").is_err());
        assert!(read("[]").is_err());
    }

    #[test]
    fn every_setting_that_may_fall_back_is_a_setting() {
        let defaults = serde_json::to_value(UserSettings::default()).unwrap();
        for (name, _) in SETTINGS_FALLBACKS {
            assert!(defaults.get(name).is_some(), "{name}");
        }
    }

    fn saved_db() -> Connection {
        let mut conn = Connection::open_in_memory().expect("in-memory DB");
        super::super::migrations::run(&mut conn).expect("migrations");
        let tx = conn.transaction().unwrap();
        super::super::repo::save(&tx, &BrowserState::new_with_defaults()).unwrap();
        tx.commit().unwrap();
        conn
    }

    /// A default state saved, changed in place with `sql` as a newer build
    /// might have left it, and loaded again.
    fn reloaded(sql: &str, args: impl rusqlite::Params) -> StorageResult<Option<BrowserState>> {
        let conn = saved_db();
        conn.execute(sql, args).unwrap();
        super::super::repo::load(&conn)
    }

    fn with_settings(edit: impl FnOnce(&mut Value)) -> StorageResult<Option<BrowserState>> {
        let settings = UserSettings {
            compact: true,
            keybindings: HashMap::from([(KeyAction::NewTab, "Cmd+T".into())]),
            ai: AiSettings {
                model: "claude-x".into(),
                base_url: Some("http://127.0.0.1:1/v1".into()),
                ..AiSettings::default()
            },
            ..UserSettings::default()
        };
        let mut value = serde_json::to_value(settings).unwrap();
        edit(&mut value);
        reloaded("UPDATE settings SET value = ?1", params![value.to_string()])
    }

    fn fails_naming(result: StorageResult<Option<BrowserState>>, field: &str) {
        let err = result.expect_err("the load should fail");
        assert!(err.to_string().contains(field), "{err}");
    }

    #[test]
    fn settings_a_newer_build_wrote_keep_every_value_this_build_reads() {
        let state = with_settings(|v| {
            v["layout"] = "spiral".into();
            v["keybindings"]["teleport"] = "Cmd+P".into();
            v["ai"]["provider"] = "oracle".into();
        })
        .unwrap()
        .expect("a saved state");
        assert!(state.settings.compact);
        assert_eq!(state.settings.layout, LayoutMode::default());
        assert_eq!(
            state.settings.keybindings,
            HashMap::from([(KeyAction::NewTab, "Cmd+T".to_string())])
        );
        assert_eq!(state.settings.ai, AiSettings::default());
    }

    #[test]
    fn a_setting_without_a_fallback_that_does_not_read_fails_the_load() {
        fails_naming(
            with_settings(|v| v["default_privacy_mode"] = "paranoid".into()),
            "default_privacy_mode",
        );
        let sites = with_settings(|v| {
            v["site_protection_overrides"] = serde_json::json!({"a.test": 1});
        })
        .expect_err("the load should fail")
        .to_string();
        assert!(sites.contains("site_protection_overrides"), "{sites}");
        assert!(
            !sites.contains("a.test"),
            "a site reached the error: {sites}"
        );
        fails_naming(
            with_settings(|v| v["always_private"] = "sometimes".into()),
            "always_private",
        );
        fails_naming(
            with_settings(|v| {
                v.as_object_mut().unwrap().remove("default_privacy_mode");
                v["layout"] = "spiral".into();
            }),
            "default_privacy_mode",
        );
    }

    #[test]
    fn a_container_that_does_not_read_fails_the_load() {
        let conn = saved_db();
        conn.execute("UPDATE containers SET privacy_mode = 'paranoid'", [])
            .unwrap();
        fails_naming(super::super::repo::load(&conn), "a container");
        let conn = saved_db();
        conn.execute("UPDATE workspaces SET privacy_mode = 'paranoid'", [])
            .unwrap();
        fails_naming(super::super::repo::load(&conn), "privacy mode");
    }

    #[test]
    fn a_setting_this_build_does_not_know_outlives_a_save_here() {
        for layout in ["top_tabs", "spiral"] {
            let mut conn = saved_db();
            let mut value = serde_json::to_value(UserSettings::default()).unwrap();
            value["layout"] = layout.into();
            value["comet"] = 1.into();
            value["ai"]["comet"] = 2.into();
            conn.execute("UPDATE settings SET value = ?1", params![value.to_string()])
                .unwrap();
            let state = super::super::repo::load(&conn)
                .unwrap()
                .expect("a saved state");
            let tx = conn.transaction().unwrap();
            super::super::repo::save(&tx, &state).unwrap();
            tx.commit().unwrap();
            let again = super::super::repo::load(&conn)
                .unwrap()
                .expect("a saved state");
            assert_eq!(
                again.settings.ai.unknown.get("comet"),
                Some(&2.into()),
                "{layout}"
            );
            assert_eq!(
                again.settings.unknown.get("comet"),
                Some(&1.into()),
                "{layout}"
            );
        }
    }

    #[test]
    fn an_unknown_accent_or_split_layout_falls_back_and_the_tabs_stay() {
        let before = BrowserState::new_with_defaults().tabs.len();
        let state = reloaded(
            "UPDATE workspaces SET accent = 'chartreuse', pane_tree = '{\"grid\":1}'",
            [],
        )
        .unwrap()
        .expect("a saved state");
        assert_eq!(state.tabs.len(), before);
        for w in &state.workspaces {
            assert_eq!(w.accent, AccentColor::default());
            assert_eq!(w.pane_tree, None);
        }
    }

    #[test]
    fn a_folder_colour_this_build_lacks_falls_back_and_an_unreadable_folder_fails() {
        let folder = |accent: &str, name: &str| {
            format!(
                r#"[{{"id":"7d3c9a52-1f0e-4b8e-9a6f-2c1d0e5b4a39",{name}"accent":"{accent}","collapsed":false,"position":0}}]"#
            )
        };
        let state = reloaded(
            "UPDATE workspaces SET tab_folders = ?1",
            params![folder("chartreuse", r#""name":"Work","#)],
        )
        .unwrap()
        .expect("a saved state");
        for w in &state.workspaces {
            assert_eq!(w.tab_folders.len(), 1);
            assert_eq!(w.tab_folders[0].name, "Work");
            assert_eq!(w.tab_folders[0].accent, AccentColor::default());
        }
        let unnamed = reloaded(
            "UPDATE workspaces SET tab_folders = ?1",
            params![folder("mint", "")],
        );
        assert!(unnamed.is_err());
    }
}
