// Copyright (C) 2026 yrmuq
// SPDX-License-Identifier: GPL-3.0-or-later

use serde_json::Value;

pub const APP_ID: &str = crate::channel::ID;
pub const APP_NAME: &str = crate::channel::NAME;

const TOGGLE: &[&str] = &[
    "automation",
    "cover",
    "fan",
    "humidifier",
    "input_boolean",
    "light",
    "media_player",
    "remote",
    "siren",
    "switch",
    "valve",
];
const POWER: &[&str] = &["climate", "water_heater"];
const QUIET: &[&str] = &[
    "",
    "off",
    "unknown",
    "unavailable",
    "disarmed",
    "unlocked",
    "closed",
    "standby",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entity {
    pub entity_id: String,
    pub name: String,
    pub domain: String,
    pub state: String,
    pub updated: String,
    pub members: Vec<String>,
    pub capable: bool,
}

pub fn base_url(value: &str) -> Result<String, ()> {
    let url = reqwest::Url::parse(value.trim()).map_err(|_| ())?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(());
    }
    Ok(url.as_str().trim_end_matches('/').to_owned())
}

pub fn same_server(old: &str, new: &str) -> bool {
    match (reqwest::Url::parse(old), reqwest::Url::parse(new)) {
        (Ok(a), Ok(b)) => a.origin() == b.origin(),
        _ => false,
    }
}

pub fn ws_url(url: &str) -> Result<String, ()> {
    let base = base_url(url)?;
    Ok(format!("{}/api/websocket", base.replacen("http", "ws", 1)))
}

pub fn registration_body(
    device_id: &str,
    device_name: &str,
    version: &str,
    os_version: &str,
) -> Value {
    serde_json::json!({
        "device_id": device_id,
        "app_id": APP_ID,
        "app_name": APP_NAME,
        "app_version": version,
        "device_name": device_name,
        "manufacturer": "PC",
        "model": "KDE",
        "os_name": "Linux",
        "os_version": os_version,
        "supports_encryption": false,
        "app_data": {"push_websocket_channel": true},
    })
}

pub fn action_for(entity_id: &str, state: &str) -> Option<(&'static str, String)> {
    let (domain, _) = entity_id.split_once('.')?;
    if domain == "script" && state.is_empty() {
        return Some(("script", "turn_on".into()));
    }
    if matches!(state, "" | "unknown" | "unavailable") {
        return None;
    }
    if TOGGLE.contains(&domain) {
        return Some((domain_static(domain)?, "toggle".into()));
    }
    if domain == "script" {
        return Some(("script", "turn_on".into()));
    }
    if domain == "group" {
        return match state {
            "on" => Some(("homeassistant", "turn_off".into())),
            "off" => Some(("homeassistant", "turn_on".into())),
            _ => None,
        };
    }
    if domain == "lock" {
        return match state {
            "locked" => Some(("lock", "unlock".into())),
            "unlocked" => Some(("lock", "lock".into())),
            _ => None,
        };
    }
    if domain == "alarm_control_panel" {
        return match state {
            "armed_home"
            | "armed_away"
            | "armed_night"
            | "armed_vacation"
            | "armed_custom_bypass" => Some(("alarm_control_panel", "alarm_disarm".into())),
            "disarmed" => Some(("alarm_control_panel", "alarm_arm_away".into())),
            _ => None,
        };
    }
    if POWER.contains(&domain) {
        let service = if state == "off" {
            "turn_on"
        } else {
            "turn_off"
        };
        return Some((domain_static(domain)?, service.into()));
    }
    None
}

fn domain_static(domain: &str) -> Option<&'static str> {
    TOGGLE
        .iter()
        .chain(POWER.iter())
        .copied()
        .find(|item| *item == domain)
}

pub fn notification_text(event: &Value) -> Option<(String, String)> {
    let event = event.as_object()?;
    if !event.contains_key("title") && !event.contains_key("message") {
        return None;
    }
    let title = event
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let message = event
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let title = if event
        .get("title")
        .map(|v| !v.is_string() && !v.is_null())
        .unwrap_or(false)
    {
        event
            .get("title")
            .map(|v| v.to_string())
            .unwrap_or_default()
    } else {
        title.to_string()
    };
    let message = if event
        .get("message")
        .map(|v| !v.is_string() && !v.is_null())
        .unwrap_or(false)
    {
        event
            .get("message")
            .map(|v| v.to_string())
            .unwrap_or_default()
    } else {
        message.to_string()
    };
    let title = title.trim().to_string();
    let message = message.trim().to_string();
    if title.is_empty() && message.is_empty() {
        return None;
    }
    let title = if title.is_empty() {
        APP_NAME.to_string()
    } else {
        title
    };
    Some((title, message))
}

pub fn notification_image(event: &Value) -> Option<String> {
    fn text(value: Option<&Value>) -> Option<String> {
        let raw = value?.as_str()?.trim();
        if raw.is_empty() {
            None
        } else {
            Some(raw.to_string())
        }
    }
    let data = event.get("data");
    if let Some(found) = text(data.and_then(|item| item.get("image")))
        .or_else(|| text(data.and_then(|item| item.get("image_url"))))
        .or_else(|| {
            text(
                data.and_then(|item| item.get("attachment"))
                    .and_then(|item| item.get("url")),
            )
        })
        .or_else(|| text(data.and_then(|item| item.get("attachment"))))
        .or_else(|| text(event.get("image")))
    {
        return Some(found);
    }
    let entity = data
        .and_then(|item| item.get("entity_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(id) = entity.strip_prefix("camera.") {
        if !id.is_empty() && !id.contains('/') {
            return Some(format!("/api/camera_proxy/{entity}"));
        }
    }
    None
}

pub fn confirm_id(event: &Value) -> Option<String> {
    let value = event.get("hass_confirm_id")?.as_str()?;
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

pub fn entities_from_states(states: &Value) -> Vec<Entity> {
    let Some(list) = states.as_array() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for st in list {
        let Some(eid) = st.get("entity_id").and_then(Value::as_str) else {
            continue;
        };
        if !eid.contains('.') {
            continue;
        }
        let state = st
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let domain = eid
            .split_once('.')
            .map(|(d, _)| d.to_string())
            .unwrap_or_default();
        if !matches!(
            domain.as_str(),
            "lock" | "alarm_control_panel" | "script" | "group"
        ) && domain_static(&domain).is_none()
        {
            continue;
        }
        let attrs = &st["attributes"];
        let members = if domain == "group" {
            attrs["entity_id"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        } else {
            Vec::new()
        };
        let required = match domain.as_str() {
            "media_player" => 128 | 256,
            "cover" | "valve" | "siren" => 1 | 2,
            "climate" => 128 | 256,
            "water_heater" => 8,
            "alarm_control_panel" if state == "disarmed" => 2,
            _ => 0,
        };
        let capable = attrs["supported_features"].as_u64().unwrap_or(0) & required == required;
        let name = st
            .get("attributes")
            .and_then(|a| a.get("friendly_name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(eid)
            .to_string();
        out.push(Entity {
            entity_id: eid.to_string(),
            name,
            domain,
            state,
            members,
            capable,
            updated: st["last_updated"].as_str().unwrap_or_default().into(),
        });
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then(a.entity_id.cmp(&b.entity_id))
    });
    out
}

impl Entity {
    pub fn supported(&self, entities: &std::collections::HashMap<String, Entity>) -> bool {
        self.capable
            && (self.domain != "group"
                || (!self.members.is_empty()
                    && self.members.iter().all(|id| {
                        entities.get(id).is_some_and(|member| {
                            member.capable
                                && TOGGLE.contains(&member.domain.as_str())
                                && matches!(member.state.as_str(), "on" | "off")
                        })
                    })))
    }

    pub fn ready(&self, entities: &std::collections::HashMap<String, Entity>) -> bool {
        self.supported(entities) && action_for(&self.entity_id, &self.state).is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Change {
    pub id: String,
    pub updated: String,
    pub entity: Option<Entity>,
}

pub fn state_event(event: &Value) -> Option<Change> {
    if event.get("event_type").and_then(Value::as_str) != Some("state_changed") {
        return None;
    }
    let data = event.get("data")?;
    let state = data.get("new_state")?;
    let id = data
        .get("entity_id")
        .or_else(|| state.get("entity_id"))?
        .as_str()?;
    let entity = if state.is_null() {
        None
    } else {
        let entity = entities_from_states(&Value::Array(vec![state.clone()])).pop()?;
        if entity.entity_id != id {
            return None;
        }
        Some(entity)
    };
    let updated = state["last_updated"]
        .as_str()
        .or_else(|| event["time_fired"].as_str())
        .unwrap_or_default()
        .to_owned();
    Some(Change {
        id: id.into(),
        updated,
        entity,
    })
}

pub fn button_label(entity_id: &str, known: Option<&Entity>, unset: &str) -> String {
    if entity_id.is_empty() {
        return unset.to_string();
    }
    let Some(known) = known else {
        return entity_id.to_string();
    };
    if known.state.is_empty() {
        known.name.clone()
    } else {
        format!("{}: {}", known.name, known.state)
    }
}

pub fn button_on(known: Option<&Entity>) -> bool {
    let Some(known) = known else { return false };
    action_for(&known.entity_id, &known.state).is_some()
        && !QUIET.iter().any(|item| *item == known.state)
}

pub fn entity_kind(entity_id: &str, known: Option<&Entity>) -> String {
    if let Some(known) = known {
        if !known.domain.is_empty() {
            return known.domain.clone();
        }
    }
    entity_id
        .split_once('.')
        .map(|(domain, _)| domain.to_string())
        .unwrap_or_default()
}

pub fn tray_label(
    entity_id: &str,
    known: Option<&Entity>,
    custom: &str,
    unset: &str,
    tiles: bool,
) -> String {
    let custom = custom.trim();
    if !custom.is_empty() {
        return custom.to_string();
    }
    if tiles {
        if entity_id.is_empty() {
            return unset.to_string();
        }
        return known
            .map(|item| item.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| entity_id.to_string());
    }
    button_label(entity_id, known, unset)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocked_states_never_choose_a_command_or_show_a_locked_door() {
        for state in [
            "jammed",
            "unknown",
            "unavailable",
            "locking",
            "unlocking",
            "open",
            "",
        ] {
            let entities = entities_from_states(
                &serde_json::json!([{"entity_id":"lock.entry","state":state}]),
            );
            assert!(!button_on(entities.first()));
            assert!(action_for("lock.entry", state).is_none());
        }
        for state in [
            "unknown",
            "unavailable",
            "pending",
            "arming",
            "triggered",
            "disarming",
        ] {
            assert!(action_for("alarm_control_panel.home", state).is_none());
        }
    }

    #[test]
    fn only_switchable_groups_and_players_are_available() {
        let items: std::collections::HashMap<_, _> = entities_from_states(&serde_json::json!([
            {"entity_id":"group.kitchen","state":"off","attributes":{"entity_id":["switch.a"]}},
            {"entity_id":"group.reading","state":"off","attributes":{"entity_id":["sensor.a"]}},
            {"entity_id":"switch.a","state":"on"},
            {"entity_id":"light.group","state":"on","attributes":{"entity_id":["light.a"]}},
            {"entity_id":"media_player.tv","state":"off","attributes":{"supported_features":128}},
            {"entity_id":"media_player.hifi","state":"off","attributes":{"supported_features":384}}
        ]))
        .into_iter()
        .map(|e| (e.entity_id.clone(), e))
        .collect();
        for id in ["group.kitchen", "light.group", "media_player.hifi"] {
            assert!(items[id].ready(&items));
        }
        for id in ["group.reading", "media_player.tv"] {
            assert!(!items[id].ready(&items));
        }
        assert_eq!(
            action_for("group.kitchen", "off"),
            Some(("homeassistant", "turn_on".into()))
        );
    }

    #[test]
    fn urls_follow_the_scheme() {
        assert_eq!(
            ws_url("HTTPS://HA.local/prefix/").unwrap(),
            "wss://ha.local/prefix/api/websocket"
        );
        for bad in ["https://ha?a", "http://ha/#frag", "http://user@ha/"] {
            assert!(base_url(bad).is_err());
        }
        assert!(same_server("https://ha", "https://HA:443/prefix"));
        for other in ["http://ha", "https://ha:8080", "https://other"] {
            assert!(!same_server("https://ha", other));
        }
        assert_eq!(
            ws_url("https://ha.local/").unwrap(),
            "wss://ha.local/api/websocket"
        );
        assert_eq!(
            ws_url("http://ha.local").unwrap(),
            "ws://ha.local/api/websocket"
        );
        assert!(ws_url("ha.local").is_err());
    }

    #[test]
    fn toggle_domains_and_alarm() {
        assert_eq!(action_for("light.kitchen", "on").unwrap().1, "toggle");
        assert_eq!(action_for("script.leave", "").unwrap().1, "turn_on");
        assert_eq!(action_for("lock.door", "locked").unwrap().1, "unlock");
        assert_eq!(action_for("lock.door", "unlocked").unwrap().1, "lock");
        assert_eq!(
            action_for("alarm_control_panel.home", "armed_away")
                .unwrap()
                .1,
            "alarm_disarm"
        );
        assert_eq!(
            action_for("alarm_control_panel.home", "disarmed")
                .unwrap()
                .1,
            "alarm_arm_away"
        );
        assert_eq!(action_for("climate.hall", "off").unwrap().1, "turn_on");
        assert_eq!(action_for("climate.hall", "heat").unwrap().1, "turn_off");
        assert!(action_for("sensor.temp", "20").is_none());
    }

    #[test]
    fn notification_and_entities() {
        let event =
            serde_json::json!({"title": "Door", "message": "open", "hass_confirm_id": "abc"});
        assert_eq!(
            notification_text(&event).unwrap(),
            ("Door".into(), "open".into())
        );
        assert_eq!(confirm_id(&event).unwrap(), "abc");
        let photo = serde_json::json!({"title": "Cam", "message": "motion", "data": {"image": "/api/camera_proxy/camera.door"}});
        assert_eq!(
            notification_image(&photo).as_deref(),
            Some("/api/camera_proxy/camera.door")
        );
        let attached = serde_json::json!({"title": "Cam", "message": "motion", "data": {"attachment": {"url": "https://ha.local/a.jpg"}}});
        assert_eq!(
            notification_image(&attached).as_deref(),
            Some("https://ha.local/a.jpg")
        );
        let camera = serde_json::json!({"title": "Cam", "message": "motion", "data": {"entity_id": "camera.yard"}});
        assert_eq!(
            notification_image(&camera).as_deref(),
            Some("/api/camera_proxy/camera.yard")
        );
        assert!(notification_image(&event).is_none());
        let states = serde_json::json!([
            {"entity_id": "light.a", "state": "on", "attributes": {"friendly_name": "Lamp"}},
            {"entity_id": "sensor.x", "state": "1", "attributes": {}}
        ]);
        let found = entities_from_states(&states);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "Lamp");
        assert!(button_on(Some(&found[0])));
        assert_eq!(button_label("", None, "Not set"), "Not set");
        assert_eq!(
            tray_label("light.a", Some(&found[0]), " Lamp ", "Not set", false),
            "Lamp"
        );
        assert_eq!(
            tray_label("light.a", Some(&found[0]), "", "Not set", true),
            "Lamp"
        );
        assert_eq!(entity_kind("light.a", Some(&found[0])), "light");
    }
}
