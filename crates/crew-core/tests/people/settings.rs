//! Preference boundaries, stale updates and uploaded avatars.

use std::io::Cursor;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use crew_core::settings::personal;
use image::{ImageFormat, RgbImage};
use serde_json::{Map, Value, json};

use crate::case::{Case, OTHER, OWNER, denied};

fn picture(format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(vec![]);
    RgbImage::from_pixel(16, 16, image::Rgb([0, 128, 128])).write_to(&mut out, format).unwrap();
    out.into_inner()
}

impl Case {
    fn profile(&self) -> Map<String, Value> {
        self.open(OWNER, personal).unwrap()
    }
    fn set(&self, group: &str, values: Value) -> crew_core::Result<Value> {
        self.try_act("settings", OWNER, json!({"group": group, "values": values}))
    }
}

#[test]
fn notch_key_requires_canonical_nonconflicting_modifier() {
    let case = Case::new();
    for key in [
        "A", "Shift+B", "Alt+Tab", "Control+K", "Meta+1", "Control+N", "Alt+Alt+A", "Control+Enter", "Control+Shift",
        "Control+Alt+Shift+1+2", "Meta+ B",
    ] {
        denied(422, case.set("personal", json!({"notchKey": key})));
    }
    for key in ["Control+Shift+N", "Alt+Space", "Meta+Shift+5", "Alt+Meta+U"] {
        case.set("personal", json!({"notchKey": key})).unwrap();
        assert_eq!(case.profile()["notchKey"], key);
    }
}

#[test]
fn the_notch_rests_on_the_logo_or_on_mercury() {
    let case = Case::new();
    assert_eq!(case.profile()["rest"], "Mercury");
    case.set("personal", json!({"rest": "Logo"})).unwrap();
    assert_eq!(case.profile()["rest"], "Logo");
    denied(422, case.set("personal", json!({"rest": "Clock"})));
}

#[test]
fn zone_and_name_are_checked() {
    let case = Case::new();
    for zone in ["Invalid", "", &"X".repeat(140), "../relative"] {
        denied(422, case.set("personal", json!({"zone": zone})));
    }
    assert_eq!(denied(422, case.set("personal", json!({"name": "  "}))), "Please enter a name.");
    for zone in ["Pacific/Kiritimati", "America/Los_Angeles", "Automatic"] {
        case.set("personal", json!({"zone": zone})).unwrap();
        assert_eq!(case.profile()["zone"], zone);
    }
}

#[test]
fn avatar_and_logo_require_matching_raster_bytes() {
    let case = Case::new();
    let uri = |kind: &str, data: &[u8]| format!("data:image/{kind};base64,{}", STANDARD.encode(data));
    let png = picture(ImageFormat::Png);
    for (field, group) in [("photo", "personal"), ("logo", "workspace")] {
        for value in [
            "X".to_string(),
            "data:image/png;base64,!!".into(),
            uri("png", b""),
            uri("png", &[b'x'; 215_001]),
            uri("png", &picture(ImageFormat::Jpeg)),
            uri("png", &png[..20]),
            uri("png", &png[..png.len() - 14]),
            uri("gif", &png),
        ] {
            denied(422, case.set(group, json!({field: value})));
        }
        let mut before = String::new();
        for (kind, format) in [("png", ImageFormat::Png), ("jpeg", ImageFormat::Jpeg), ("webp", ImageFormat::WebP)] {
            let value = uri(kind, &picture(format));
            let saved = case.set(group, json!({field: value})).unwrap();
            assert_eq!(saved["previous"][field], before);
            assert_eq!(saved["saved"][field], value);
            before = value;
        }
        case.set(group, json!({field: ""})).unwrap();
    }
}

#[test]
fn undo_rechecks_saved_fields_and_membership() {
    let case = Case::new();
    let older = case.set("personal", json!({"name": "  Sky  ", "title": "Pilot"})).unwrap();
    assert_eq!(older["saved"], json!({"name": "Sky", "title": "Pilot"}));
    case.set("personal", json!({"title": "Lead"})).unwrap();
    let undo = json!({"group": "personal", "values": older["previous"], "previous": older["saved"]});
    denied(409, case.try_act("settings", OWNER, undo));
    assert_eq!(case.profile()["title"], "Lead");
    case.join(OTHER, "member");
    denied(403, case.try_act("settings", OTHER, json!({"group": "workspace", "values": {"effort": "High"}})));
    let level = |level: &str| json!({"group": "member", "values": {"notifyAgents": {&case.lead.id: level}}});
    denied(404, case.try_act("settings", OTHER, level("Everything")));
    denied(422, case.try_act("settings", OWNER, level("Loud")));
    case.act("settings", level("Needs you"));
    for values in [
        json!({"banners": "perhaps"}),
        json!({"pause": -1}),
        json!({"quietStart": "24:01"}),
        json!({"quietEnd": "1:00"}),
        json!({"scale": 98}),
        json!({"notchHeight": 150}),
        json!({"unknown": true}),
    ] {
        denied(422, case.set("personal", values));
    }
}

#[test]
fn a_refused_value_says_what_is_possible() {
    let case = Case::new();
    let why = |values| denied(422, case.set("personal", values));
    assert_eq!(why(json!({"scale": 98})), "Scale: Input should be 90, 100, 110 or 125");
    assert_eq!(why(json!({"look": "x"})), "Look: Input should be 'Graphite', 'Harbor', 'Umber', 'Dusk' or 'Light'");
    assert_eq!(why(json!({"pause": -1})), "Pause: Input should be greater than or equal to 0");
    assert_eq!(why(json!({"unknown": true})), "Unknown: Extra inputs are not permitted");
}

#[test]
fn layout_and_pins_are_checked_and_defaults_are_complete() {
    let case = Case::new();
    let hired = case.hire("Specialist", json!({}));
    assert_eq!(denied(422, case.set("member", json!({"pins": [case.lead.id]}))), "Mercury is always pinned.");
    let twice = json!({"pins": [hired.id, hired.id]});
    assert_eq!(denied(422, case.set("member", twice)), "An agent can only be pinned once.");
    case.set("member", json!({"pins": [hired.id]})).unwrap();
    let widget = |name: &str, width: i64| json!({"name": name, "width": width, "height": 1});
    denied(422, case.set("member", json!({"layout": [widget("Brain", 13)]})));
    denied(422, case.set("member", json!({"layout": [widget("Weather", 4)]})));
    let repeated = json!({"layout": [widget("Brain", 4), widget("Brain", 5)]});
    assert_eq!(denied(422, case.set("member", repeated)), "Each widget can appear once.");
    let member = case.open(OWNER, crew_core::settings::member).unwrap();
    assert_eq!(member["pins"], json!([hired.id]));
    assert_eq!(member["layout"].as_array().unwrap().len(), 7);
    assert_eq!(member["layout"][4], json!({"name": "Today", "width": 12, "height": 1}));
    assert_eq!(member["panelWidth"], 381);
    let message = denied(422, case.set("workspace", json!({"model": "Hosted"})));
    assert_eq!(message, "Select an available model.");
    denied(422, case.set("workspace", json!({"website": "http://example.invalid"})));
}

#[test]
fn changing_the_company_website_drops_the_daily_check() {
    let case = Case::new();
    case.seed(OWNER, "auditPlan", json!({"url": "https://old.invalid", "enabled": true}), "workspace");
    case.set("workspace", json!({"effort": "Low"})).unwrap();
    assert_eq!(case.items("auditPlan").len(), 1);
    case.set("workspace", json!({"website": "https://new.invalid"})).unwrap();
    assert!(case.items("auditPlan").is_empty());
}

#[test]
fn the_quick_ask_key_the_screens_and_the_window_glass_are_saved_and_checked() {
    let case = Case::new();
    let profile = case.profile();
    assert_eq!((&profile["askKey"], &profile["askShortcut"], &profile["glass"]), (&json!("Meta+Shift+Space"), &json!(true), &json!(true)));
    assert_eq!((&profile["notchPlace"], &profile["notchDisplay"], &profile["notchEvery"]), (&json!("Screen"), &json!(""), &json!(false)));
    denied(422, case.set("personal", json!({"askKey": "Shift+K"})));
    denied(422, case.set("personal", json!({"askKey": "Meta+N"})));
    denied(422, case.set("personal", json!({"notchPlace": "Pocket"})));
    case.set("personal", json!({"askKey": "Control+Alt+J", "askShortcut": false, "dockDisplay": "Studio", "glass": false})).unwrap();
    assert_eq!(case.profile()["askKey"], "Control+Alt+J");
    assert_eq!(case.profile()["dockDisplay"], "Studio");
}
