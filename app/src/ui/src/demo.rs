//! A core that only shows a saved state, for looking at the screens without
//! a core: `BLUECASTER_UI_DEMO=<file.json>`. The file is a snapshot (the
//! "state" of a snapshot message), or `{"state": <snapshot>, "answers":
//! {"<method>": <result>, ...}}` with the answers of other requests; a
//! request without one fails, but `shared_radio.scan`, which finds three
//! sample peripherals in developer mode. `BLUECASTER_UI_ROUTE=<route>` opens that screen
//! ("codecs", "adapter/afh", "setup", or "flyout" for the tray flyout); the
//! window then opens without taking the focus, and
//! `BLUECASTER_UI_SIZE=<width>x<height>` sets its size. With a route set,
//! four more open one part of a screen: `BLUECASTER_UI_SETUP_STEP=<n>` the
//! setup's step n (0 is the first), `BLUECASTER_UI_DIAG_TAB=<tab>` that tab
//! of Diagnostics ("radio", "sharing", "capture", "mic", "flow", "log"),
//! `BLUECASTER_UI_DEV_TAB=<tab>` that tab of Developer ("auracast", "tws",
//! "measure", ...), `BLUECASTER_UI_SETTINGS_TAB=<tab>` that tab of Settings
//! ("general", "shortcuts", "updates", "advanced"), and
//! `BLUECASTER_UI_DIAG_SCAN=1` starts the Wi-Fi scan of Diagnostics > Radio.
//! `BLUECASTER_UI_DEMO_CALLS=<file>` writes every request to that file.
//! A build with the `ui-shot` feature also takes a picture of the screen
//! without showing the window (shot.rs).

use std::sync::{Arc, Mutex};

use ipc::{ErrorInfo, Msg, Snapshot, SpatialControls, SpatialSelect, SpatialSlider};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::core::{ConnStatus, Transport};

pub struct Demo {
    snapshot: Value,
    answers: serde_json::Map<String, Value>,
    spatial_controls: Mutex<std::collections::HashMap<String, SpatialControls>>,
}

/// The screen to open and the window's size, for looking at one screen
pub fn route() -> Option<String> {
    std::env::var("BLUECASTER_UI_ROUTE").ok()
}

pub fn size() -> Option<(f32, f32)> {
    let text = std::env::var("BLUECASTER_UI_SIZE").ok()?;
    let (w, h) = text.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// The windows stay off the screen: a picture is being taken (shot.rs)
pub fn hidden() -> bool {
    cfg!(feature = "ui-shot") && std::env::var_os("BLUECASTER_UI_SHOT").is_some()
}

/// A variable that only counts together with `BLUECASTER_UI_ROUTE`
fn with_route(name: &str) -> Option<String> {
    route().and_then(|_| std::env::var(name).ok())
}

/// The setup's step to open on
pub fn setup_step() -> Option<usize> {
    with_route("BLUECASTER_UI_SETUP_STEP")?.parse().ok()
}

/// The Diagnostics tab to open on
pub fn diag_tab() -> Option<String> {
    with_route("BLUECASTER_UI_DIAG_TAB")
}

/// The Developer tab to open on
pub fn dev_tab() -> Option<String> {
    with_route("BLUECASTER_UI_DEV_TAB")
}

/// The Settings tab to open on
pub fn settings_tab() -> Option<String> {
    with_route("BLUECASTER_UI_SETTINGS_TAB")
}

/// Diagnostics > Radio scans for Wi-Fi at once
pub fn diag_scan() -> bool {
    with_route("BLUECASTER_UI_DIAG_SCAN").is_some()
}

/// The demo core of the file `BLUECASTER_UI_DEMO` names, if set and readable
pub fn from_env() -> Option<Arc<dyn Transport>> {
    let path = std::env::var_os("BLUECASTER_UI_DEMO")?;
    let text = std::fs::read_to_string(&path).map_err(|e| tracing::error!("the demo state does not open: {e}")).ok()?;
    let mut file: Value = serde_json::from_str(&text).map_err(|e| tracing::error!("the demo state: {e}")).ok()?;
    let answers = match file.get_mut("answers").map(Value::take) {
        Some(Value::Object(a)) => a,
        _ => Default::default(),
    };
    let snapshot = file.get_mut("state").map(Value::take).unwrap_or(file);
    if let Err(e) = serde_json::from_value::<Snapshot>(snapshot.clone()) {
        tracing::error!("the demo state is no snapshot: {e}");
        return None;
    }
    Some(Arc::new(Demo { snapshot, answers, spatial_controls: Default::default() }))
}

fn demo_engines() -> Value {
    json!([
        {
            "id": "sony-native-reference",
            "label": "Sony — reference",
            "path": r"C:\engines\sony-native-reference\sony.exe",
            "family": "sony"
        },
        {
            "id": "personal-hpp-ba",
            "label": "Sony XM6 BA",
            "path": r"C:\engines\personal-hpp-ba\hpp.exe",
            "family": "sony"
        },
        {
            "id": "experimental-stft",
            "label": "Upmixer",
            "path": r"C:\engines\experimental-stft\upmixer.exe",
            "family": "upmixer"
        }
    ])
}

fn default_spatial_controls() -> SpatialControls {
    SpatialControls {
        supported: true,
        sliders: vec![
            SpatialSlider {
                key: "center_focus".into(),
                label: "Center focus".into(),
                min: 0.0,
                max: 1.0,
                step: 0.05,
                default: 0.3,
                value: 0.3,
            },
            SpatialSlider {
                key: "ambience_spread".into(),
                label: "Ambience spread".into(),
                min: 0.0,
                max: 1.0,
                step: 0.05,
                default: 0.5,
                value: 0.5,
            },
        ],
        selects: vec![SpatialSelect {
            key: "correction".into(),
            label: "Speaker correction".into(),
            options: vec!["none".into(), "sony-xm6-ba".into(), "autoeq".into()],
            default: "sony-xm6-ba".into(),
            value: "sony-xm6-ba".into(),
        }],
    }
}

fn demo_spatial_controls(
    store: &Mutex<std::collections::HashMap<String, SpatialControls>>,
    params: Option<&Value>,
) -> Result<Value, ErrorInfo> {
    let profile = params.and_then(|v| v.get("profile")).and_then(Value::as_str).unwrap_or_default();
    let map = store.lock().unwrap_or_else(|e| e.into_inner());
    let controls = map.get(profile).cloned().unwrap_or_else(default_spatial_controls);
    Ok(serde_json::to_value(controls).unwrap_or(Value::Null))
}

fn demo_set_spatial_controls(
    store: &Mutex<std::collections::HashMap<String, SpatialControls>>,
    params: Option<&Value>,
) -> Result<Value, ErrorInfo> {
    let Some(params) = params else {
        return Err(ErrorInfo { code: "invalid_params".into(), message: Msg::new("") });
    };
    let profile = params.get("profile").and_then(Value::as_str).unwrap_or_default().to_owned();
    let Some(values) = params.get("values").and_then(Value::as_object) else {
        return Err(ErrorInfo { code: "invalid_params".into(), message: Msg::new("") });
    };
    let mut map = store.lock().unwrap_or_else(|e| e.into_inner());
    let controls = map.entry(profile).or_insert_with(default_spatial_controls);
    for (k, v) in values {
        if let Some(slider) = controls.sliders.iter_mut().find(|s| s.key == *k) {
            let Some(num) = v.as_f64() else {
                return Err(ErrorInfo { code: "invalid_params".into(), message: Msg::new("") });
            };
            if !(slider.min..=slider.max).contains(&num) {
                return Err(ErrorInfo { code: "invalid_params".into(), message: Msg::new("") });
            }
            slider.value = num;
        } else if let Some(sel) = controls.selects.iter_mut().find(|s| s.key == *k) {
            let Some(s) = v.as_str() else {
                return Err(ErrorInfo { code: "invalid_params".into(), message: Msg::new("") });
            };
            if !sel.options.iter().any(|o| o == s) {
                return Err(ErrorInfo { code: "invalid_params".into(), message: Msg::new("") });
            }
            sel.value = s.to_owned();
        }
    }
    Ok(serde_json::to_value(controls.clone()).unwrap_or(Value::Null))
}

/// What `shared_radio.scan` finds without an answer in the file: three
/// sample peripherals (a controller, a keyboard with a static random
/// address, an unnamed one whose address changes), in developer mode only,
/// as the core
fn shared_radio_scan(snapshot: &Value) -> Result<Value, ErrorInfo> {
    if snapshot["settings"]["developer_mode"] != Value::Bool(true) {
        return Err(ErrorInfo {
            code: "shared_radio.developer".into(),
            message: Msg::new("error.shared_scan_developer"),
        });
    }
    Ok(json!([
        {"address": "AC:8E:BD:28:83:A3", "name": "Xbox Wireless Controller", "rssi": -52, "appearance": 0x03c4,
         "random": false, "connectable": true},
        {"address": "F3:11:22:33:44:55", "name": "MX Keys", "rssi": -61, "appearance": 0x03c1, "random": true,
         "connectable": true},
        {"address": "5A:01:02:03:04:05", "name": "", "rssi": -80, "appearance": 0, "random": true,
         "connectable": true}
    ]))
}

/// Appends each request as one JSON line to the file
/// `BLUECASTER_UI_DEMO_CALLS` names, so a test can see what a press sent
fn record_call(method: &str, params: Option<&Value>) {
    use std::io::Write;
    let Some(path) = std::env::var_os("BLUECASTER_UI_DEMO_CALLS") else { return };
    let line = serde_json::json!({ "method": method, "params": params });
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{line}");
    }
}

impl Transport for Demo {
    fn status(&self) -> ConnStatus {
        ConnStatus::Connected { server: "demo".into() }
    }

    fn call(&self, method: String, params: Option<Value>) -> oneshot::Receiver<Result<Value, ErrorInfo>> {
        record_call(&method, params.as_ref());
        let (tx, rx) = oneshot::channel();
        let answer = match method.as_str() {
            "state.snapshot" => Ok(self.snapshot.clone()),
            "diag.subscribe" => Ok(Value::Null),
            // No lines unless the file gives some
            "diag.recent_logs" => Ok(self.answers.get("diag.recent_logs").cloned().unwrap_or(Value::Array(Vec::new()))),
            other => match self.answers.get(other) {
                Some(answer) => Ok(answer.clone()),
                None if other == "shared_radio.scan" => shared_radio_scan(&self.snapshot),
                None if other == "spatial.engines" => Ok(demo_engines()),
                None if other == "spatial.controls" => demo_spatial_controls(&self.spatial_controls, params.as_ref()),
                None if other == "spatial.set_controls" => {
                    demo_set_spatial_controls(&self.spatial_controls, params.as_ref())
                }
                None => Err(ErrorInfo { code: "demo".into(), message: Msg::new("") }),
            },
        };
        let _ = tx.send(answer);
        rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_scan_finds_three_peripherals_in_developer_mode() {
        let mut snapshot = crate::testing::snapshot();
        assert_eq!(shared_radio_scan(&snapshot).unwrap_err().code, "shared_radio.developer");
        snapshot["settings"]["developer_mode"] = json!(true);
        let found: Vec<ipc::NearbyLeDevice> = serde_json::from_value(shared_radio_scan(&snapshot).unwrap()).unwrap();
        assert_eq!(found.len(), 3);
        let demo = Demo { snapshot, answers: Default::default(), spatial_controls: Default::default() };
        let mut rx = demo.call("shared_radio.scan".into(), Some(json!({"seconds": 8})));
        assert!(matches!(rx.try_recv(), Ok(Ok(Value::Array(list))) if list.len() == 3));
    }

    #[test]
    fn the_demo_serves_and_updates_spatial_engines_and_controls() {
        let demo = Demo {
            snapshot: crate::testing::snapshot(),
            answers: Default::default(),
            spatial_controls: Default::default(),
        };
        let mut engines_rx = demo.call("spatial.engines".into(), Some(json!({"path": ""})));
        assert!(matches!(engines_rx.try_recv(), Ok(Ok(Value::Array(list))) if list.len() == 3));

        let mut controls_rx = demo.call("spatial.controls".into(), Some(json!({"profile": "XM6"})));
        let controls: SpatialControls = serde_json::from_value(controls_rx.try_recv().unwrap().unwrap()).unwrap();
        assert!(controls.supported);
        assert_eq!(controls.sliders.len(), 2);

        let mut bad_rx =
            demo.call("spatial.set_controls".into(), Some(json!({"profile": "XM6", "values": {"center_focus": 5.0}})));
        assert!(bad_rx.try_recv().unwrap().is_err());

        let mut ok_rx = demo.call(
            "spatial.set_controls".into(),
            Some(json!({"profile": "XM6", "values": {"center_focus": 0.75, "correction": "autoeq"}})),
        );
        let updated: SpatialControls = serde_json::from_value(ok_rx.try_recv().unwrap().unwrap()).unwrap();
        assert_eq!(updated.sliders[0].value, 0.75);
        assert_eq!(updated.selects[0].value, "autoeq");
    }
}
