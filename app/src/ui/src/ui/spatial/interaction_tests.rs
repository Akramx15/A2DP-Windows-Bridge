//! Headless GPUI interaction tests for XM6 spatial controls:
//! `DeviceEffects` (Home & Flyout mode/stage/profile switching and debounced
//! inline Upmixer controls), `spatial_badge`, `SpatialStage` (errors, retry,
//! upmixer-missing warning, folder normalize/save/default), and
//! `SpatialControlsDialog` (save & cancel).

use std::time::Duration;

use gpui_kit::test::{TestEventExt as _, TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AnyWindowHandle, ElementId, MouseButton, TestAppContext, point};
use serde_json::{Value, json};
use ui_model::i18n::t;

use super::*;
use crate::screens::{flyout::Flyout, home::Home};
use crate::testing::{Answer, Harness, click_at, device, profile, snapshot};

const ADDR: &str = "11:22:33:44:55:66";
const KEY: &str = "11:22:33:44:55:66";
const DEV_NAME: &str = "WH-1000XM6";
const SONY_REF: &str = r"C:\engines\sony-native-reference\sony.exe";
const SONY_BA: &str = r"C:\engines\personal-hpp-ba\hpp.exe";
const UPMIXER: &str = r"C:\engines\experimental-stft\upmixer.exe";

fn sample_engines() -> Value {
    json!([
        {
            "id": "sony-native-reference",
            "label": "Sony native (reference)",
            "path": SONY_REF,
            "family": "sony"
        },
        {
            "id": "personal-hpp-ba",
            "label": "Personalized HPP + XM6 BA",
            "path": SONY_BA,
            "family": "sony"
        },
        {
            "id": "experimental-stft",
            "label": "Upmixer + personal ear file",
            "path": UPMIXER,
            "family": "upmixer"
        }
    ])
}

fn sample_controls() -> Value {
    json!({
        "supported": true,
        "sliders": [
            {
                "key": "center_focus",
                "label": "Center focus",
                "min": 0.0,
                "max": 1.0,
                "step": 0.05,
                "default": 0.3,
                "value": 0.3
            },
            {
                "key": "ambience_spread",
                "label": "Ambience spread",
                "min": 0.0,
                "max": 1.0,
                "step": 0.05,
                "default": 0.5,
                "value": 0.5
            }
        ],
        "selects": [
            {
                "key": "correction",
                "label": "Speaker correction",
                "options": ["none", "sony-xm6-ba", "autoeq"],
                "default": "sony-xm6-ba",
                "value": "sony-xm6-ba"
            }
        ]
    })
}

fn snap_with_profile(name: &str, spatial_on: bool, path: &str, registry: &str) -> Value {
    let mut s = snapshot();
    s["devices"] = json!([device(ADDR, DEV_NAME)]);
    s["profiles"] = json!([profile(
        name,
        ADDR,
        DEV_NAME,
        json!({
            "spatial_engine": spatial_on,
            "spatial_engine_path": path,
            "spatial_engine_registry": registry
        })
    )]);
    s["active_profile"] = json!(name);
    s
}

fn click_label(h: &mut Harness, cx: &mut TestAppContext, w: AnyWindowHandle, label: &str) {
    let target = label.to_owned();
    let pos = h.on(cx, w, move |window, _| {
        window
            .elements()
            .into_iter()
            .find(|e| e.label() == Some(target.as_str()))
            .unwrap_or_else(|| panic!("no element labelled {target:?}"))
            .bounds()
            .center()
    });
    h.on(cx, w, move |window, cx| click_at(window, pos, cx));
}

fn pick_select_choice(
    h: &mut Harness,
    cx: &mut TestAppContext,
    w: AnyWindowHandle,
    select_id: ElementId,
    choice_label_text: &str,
) {
    h.on(cx, w, move |window, cx| window.click(select_id, cx));
    let target = choice_label_text.to_owned();
    let pos = h.on(cx, w, move |window, _| {
        window
            .find_all("choice")
            .into_iter()
            .find(|e| e.label() == Some(target.as_str()))
            .unwrap_or_else(|| panic!("no choice labelled {target:?}"))
            .bounds()
            .center()
    });
    h.on(cx, w, move |window, cx| click_at(window, pos, cx));
}

fn has_label(h: &mut Harness, cx: &mut TestAppContext, w: AnyWindowHandle, label: &str) -> bool {
    let target = label.to_owned();
    h.on(cx, w, move |window, _| window.elements().into_iter().any(|e| e.label() == Some(target.as_str())))
}

#[gpui_kit::test]
fn device_effects_switches_modes_and_stages(cx: &mut TestAppContext) {
    let mut h = Harness::start(cx, snap_with_profile("XM6 | Auto", true, SONY_REF, ""));
    h.answer("spatial.engines", Answer::Ok(sample_engines()));
    h.answer("spatial.controls", Answer::Ok(sample_controls()));

    let (w, _) = h.open_sized(cx, (600., 500.), |_, cx| cx.new(|cx| DeviceEffects::for_device(KEY.into(), cx)));

    // Switch Sony -> Upmixer
    click_label(&mut h, cx, w, &t("profile.spatial_upmixer"));
    let saves = h.calls("profile.save");
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0]["profile"]["spatial_engine"], true);
    assert_eq!(saves[0]["profile"]["spatial_engine_path"], UPMIXER);
    assert!(!h.calls("spatial.controls").is_empty());

    // Switch Upmixer -> Sony, then pick Sony XM6 BA stage from dropdown
    click_label(&mut h, cx, w, &t("profile.spatial_sony"));
    let saves = h.calls("profile.save");
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[1]["profile"]["spatial_engine_path"], SONY_REF);

    let stage_select_id = dev_id("home-spatial", "stage", key_hash(KEY));
    pick_select_choice(&mut h, cx, w, stage_select_id, "Sony XM6 BA");
    let saves = h.calls("profile.save");
    assert_eq!(saves.len(), 3);
    assert_eq!(saves[2]["profile"]["spatial_engine_path"], SONY_BA);

    // Switch Sony -> Off
    click_label(&mut h, cx, w, &t("profile.spatial_off"));
    let saves = h.calls("profile.save");
    assert_eq!(saves.len(), 4);
    assert_eq!(saves[3]["profile"]["spatial_engine"], false);
}

#[gpui_kit::test]
fn device_effects_switches_profiles_and_debounces_upmixer_controls(cx: &mut TestAppContext) {
    let mut s = snapshot();
    s["devices"] = json!([device(ADDR, DEV_NAME)]);
    s["profiles"] = json!([
        profile("XM6 | Auto", ADDR, DEV_NAME, json!({"spatial_engine": true, "spatial_engine_path": UPMIXER})),
        profile("XM6 | EQ", ADDR, DEV_NAME, json!({"spatial_engine": false}))
    ]);
    s["active_profile"] = json!("XM6 | Auto");

    let mut h = Harness::start(cx, s);
    h.answer("spatial.engines", Answer::Ok(sample_engines()));
    h.answer("spatial.controls", Answer::Ok(sample_controls()));
    h.answer("spatial.set_controls", Answer::Ok(sample_controls()));

    let (w, view) = h.open_sized(cx, (600., 600.), |_, cx| cx.new(|cx| DeviceEffects::for_device(KEY.into(), cx)));

    // Multiple profiles for this device -> profile dropdown is shown and enabled
    let profile_select_id = dev_id("home-spatial", "profile", key_hash(KEY));
    assert!(h.on(cx, w, {
        let id = profile_select_id.clone();
        move |window, _| window.try_find(id).is_some_and(|e| e.disabled() != Some(true))
    }));

    // Drag first slider (center_focus): should NOT save while moving or before debounce timer
    let slider_id = cx.read(|cx| view.read(cx).sliders[0].state.entity_id());
    let scope = ElementId::NamedInteger("slider".into(), slider_id.as_u64());
    let track = h.on(cx, w, |window, _| window.within(scope.clone()).find("slider-bar-container").bounds());
    let from = point(track.left() + track.size.width * 0.3, track.center().y);
    let to = point(track.left() + track.size.width * 0.8, track.center().y);
    h.on(cx, w, |window, cx| {
        window.pointer_move(from, None, cx);
        window.pointer_down(from, MouseButton::Left, cx);
        window.pointer_move(to, Some(MouseButton::Left), cx);
        // The first motion starts the native drag; the second moves it.
        window.pointer_move(to, Some(MouseButton::Left), cx);
    });
    assert!(h.calls("spatial.set_controls").is_empty(), "sent during drag move");
    assert_eq!(cx.read(|cx| view.read(cx).sliders[0].held), Some(0.8));

    h.on(cx, w, |window, cx| window.pointer_up(to, MouseButton::Left, cx));
    assert!(h.calls("spatial.set_controls").is_empty(), "sent immediately before debounce");

    // Pick speaker correction select too before timer fires -> coalesced single write
    let corr_id = dev_id("home-spatial", "sel-correction", key_hash(KEY));
    pick_select_choice(&mut h, cx, w, corr_id, &t("spatial.correction_autoeq"));
    assert!(h.calls("spatial.set_controls").is_empty(), "sent before debounce elapsed");

    cx.executor().advance_clock(Duration::from_millis(CONTROLS_DEBOUNCE_MS + 50));
    h.settle(cx);

    let writes = h.calls("spatial.set_controls");
    assert_eq!(writes.len(), 1);
    assert_eq!(writes[0]["profile"], "XM6 | Auto");
    assert_eq!(writes[0]["values"]["correction"], "autoeq");
    assert_eq!(writes[0]["values"]["center_focus"], 0.8);

    // Switch active profile via profile dropdown
    pick_select_choice(&mut h, cx, w, profile_select_id, "XM6 | EQ");
    let activated = h.calls("profile.set_active");
    assert_eq!(activated.len(), 1);
    assert_eq!(activated[0]["name"], "XM6 | EQ");
}

#[gpui_kit::test]
fn device_effects_hides_profile_picker_for_single_profile_and_shows_for_multiple(cx: &mut TestAppContext) {
    let mut s = snapshot();
    s["devices"] = json!([device(ADDR, DEV_NAME)]);
    s["profiles"] = json!([profile("XM6 | Auto", ADDR, DEV_NAME, json!({}))]);
    s["active_profile"] = json!("XM6 | Auto");

    let mut h = Harness::start(cx, s);
    h.answer("spatial.engines", Answer::Ok(sample_engines()));

    let (w, _) = h.open_sized(cx, (600., 400.), |_, cx| cx.new(|cx| DeviceEffects::for_device(KEY.into(), cx)));
    let profile_select_id = dev_id("home-spatial", "profile", key_hash(KEY));
    assert!(
        h.on(cx, w, {
            let id = profile_select_id.clone();
            move |window, _| window.try_find(id).is_none()
        }),
        "profile picker must be hidden when device has only 1 profile"
    );

    // Add a second profile for the same device -> profile picker appears
    h.edit(cx, |snap| {
        snap["profiles"].as_array_mut().unwrap().push(profile("XM6 | Night", ADDR, DEV_NAME, json!({})));
    });
    assert!(
        h.on(cx, w, move |window, _| window.try_find(profile_select_id).is_some()),
        "profile picker must appear when device has 2+ profiles"
    );
}

#[gpui_kit::test]
fn home_badge_and_flyout_effects_render_and_hide_on_broadcast(cx: &mut TestAppContext) {
    let mut h = Harness::start(cx, snap_with_profile("XM6 | Auto", true, SONY_REF, ""));
    h.answer("spatial.engines", Answer::Ok(sample_engines()));

    let (hw, _) = h.open_sized(cx, (900., 700.), |window, cx| cx.new(|cx| Home::new(window, cx)));
    assert!(has_label(&mut h, cx, hw, "Sony — المرجع القياسي"));
    assert!(has_label(&mut h, cx, hw, &t("profile.spatial_sony")));
    // Single-profile device hides the profile dropdown
    let single_profile_id = dev_id("home-spatial", "profile", key_hash(KEY));
    assert!(h.on(cx, hw, move |window, _| window.try_find(single_profile_id).is_none()));
    // Upstream Connect button remains visible and usable alongside spatial controls
    assert!(h.on(cx, hw, |window, _| window.try_find(SharedString::from(format!("connect-{KEY}"))).is_some()));

    let (fw, _) = h.open_sized(cx, (360., 600.), |window, cx| cx.new(|cx| Flyout::new(window, cx)));
    assert!(has_label(&mut h, cx, fw, &t("profile.spatial_upmixer")));
    let fly_profile_id = dev_id("flyout-spatial", "profile", key_hash(KEY));
    assert!(h.on(cx, fw, move |window, _| window.try_find(fly_profile_id).is_none()));

    // Broadcast active stream hides Flyout DeviceEffects
    h.edit(cx, |s| {
        s["stream"] = json!({
            "state": "streaming",
            "message": {"key": "status.streaming", "args": []},
            "profile": "XM6 | Auto",
            "broadcast": "Cast"
        });
    });
    assert!(!has_label(&mut h, cx, fw, &t("profile.spatial_upmixer")));
}

#[gpui_kit::test]
fn spatial_stage_handles_error_retry_missing_upmixer_and_folder_save(cx: &mut TestAppContext) {
    let mut h = Harness::start(cx, snap_with_profile("XM6 | Auto", true, SONY_REF, r"C:\old"));
    h.answer("spatial.engines", Answer::Err("engines.failed".into()));

    let (w, stage) =
        h.open_sized(cx, (900., 750.), |window, cx| cx.new(|cx| SpatialStage::new(KEY.into(), window, cx)));
    let hid = key_hash(KEY);

    // Retry button present while engines errored; clicking after fixing answer loads Sony-only list
    assert!(h.on(cx, w, |window, _| window.try_find(("stage-retry", hid)).is_some()));
    h.answer(
        "spatial.engines",
        Answer::Ok(json!([
            {"id": "sony-native-reference", "label": "Sony native (reference)", "path": SONY_REF, "family": "sony"}
        ])),
    );
    h.on(cx, w, |window, cx| window.click(("stage-retry", hid), cx));
    assert!(h.calls("spatial.engines").len() >= 2);
    assert!(has_label(&mut h, cx, w, &t("profile.spatial_upmixer_missing")));

    // Type quoted folder path -> Save folder normalizes quotes/backslashes and notifies saved
    let input = cx.read(|cx| stage.read(cx).folder_input.clone());
    h.on(cx, w, |window, cx| input.update(cx, |s, cx| s.focus(window, cx)));
    cx.update_window(w, |_, window, cx| {
        window.press("ctrl-a", cx);
        window.dispatch_keystroke(gpui_kit::Keystroke::parse("backspace").unwrap(), cx);
    })
    .unwrap();
    h.settle(cx);
    h.type_text(cx, w, r#""D:\\New\\Stages""#);
    h.on(cx, w, |window, cx| window.click(("stage-folder-save", hid), cx));

    let saves = h.calls("profile.save");
    assert_eq!(saves.len(), 1);
    assert_eq!(saves[0]["profile"]["spatial_engine_registry"], r"D:\New\Stages");
    assert_eq!(
        cx.read(|cx| app::state(cx).read(cx).notice.as_ref().map(|n| n.text.clone())),
        Some(SharedString::from(t("profile.spatial_engine_saved")))
    );

    // Default folder button resets spatial_engine_registry to ""
    h.on(cx, w, |window, cx| window.click(("stage-folder-default", hid), cx));
    let saves = h.calls("profile.save");
    assert_eq!(saves.len(), 2);
    assert_eq!(saves[1]["profile"]["spatial_engine_registry"], "");
}

#[gpui_kit::test]
fn spatial_controls_dialog_cancels_saves_and_stays_open_on_error(cx: &mut TestAppContext) {
    let mut h = Harness::start(cx, snap_with_profile("XM6 | Auto", true, SONY_REF, ""));
    h.answer("spatial.engines", Answer::Ok(sample_engines()));
    h.answer("spatial.controls", Answer::Ok(sample_controls()));

    let (w, _) = h.open_sized(cx, (900., 800.), |window, cx| cx.new(|cx| SpatialStage::new(KEY.into(), window, cx)));
    let hid = key_hash(KEY);

    // Open modal -> change select -> Cancel does NOT write spatial.set_controls
    h.on(cx, w, |window, cx| window.click(("stage-controls-open", hid), cx));
    assert!(h.on(cx, w, |window, cx| window.has_active_dialog(cx)));
    assert_eq!(h.calls("spatial.controls").len(), 1);

    let dialog_sel_id = ElementId::Name("dialog-spatial-sel-correction".into());
    pick_select_choice(&mut h, cx, w, dialog_sel_id.clone(), &t("spatial.correction_none"));
    assert!(h.calls("spatial.set_controls").is_empty());

    h.on(cx, w, |window, cx| window.click("dialog-cancel", cx));
    assert!(!h.on(cx, w, |window, cx| window.has_active_dialog(cx)));
    assert!(h.calls("spatial.set_controls").is_empty());

    // Re-open -> change select -> Save failure keeps dialog open
    h.answer("spatial.set_controls", Answer::Err("controls.write_failed".into()));
    h.on(cx, w, |window, cx| window.click(("stage-controls-open", hid), cx));
    pick_select_choice(&mut h, cx, w, dialog_sel_id, &t("spatial.correction_autoeq"));
    h.on(cx, w, |window, cx| window.click("dialog-confirm", cx));
    assert!(h.on(cx, w, |window, cx| window.has_active_dialog(cx)));
    assert_eq!(h.calls("spatial.set_controls").len(), 1);

    // Fix answer -> Save succeeds, updates values, notifies saved, and closes dialog
    h.answer("spatial.set_controls", Answer::Ok(sample_controls()));
    h.on(cx, w, |window, cx| window.click("dialog-confirm", cx));
    assert!(!h.on(cx, w, |window, cx| window.has_active_dialog(cx)));
    let writes = h.calls("spatial.set_controls");
    assert_eq!(writes.len(), 2);
    assert_eq!(writes[1]["profile"], "XM6 | Auto");
    assert_eq!(writes[1]["values"]["correction"], "autoeq");
    assert_eq!(writes[1]["values"]["center_focus"], 0.3);
    assert_eq!(
        cx.read(|cx| app::state(cx).read(cx).notice.as_ref().map(|n| n.text.clone())),
        Some(SharedString::from(t("spatial.controls_saved")))
    );
}
