//! XM6 360 spatial engine UI:
//! - [`SpatialStore`]: shared per-folder `spatial.engines` and per-profile
//!   `spatial.controls` cache
//! - [`spatial_badge`]: Home device card tag when spatial processing is on
//! - [`DeviceEffects`]: compact effect picker (Sony / Upmixer / Off), profile
//!   switcher, stage selector, and debounced inline Upmixer controls on Home &
//!   in the Flyout
//! - [`SpatialStage`]: full Codecs configuration section (error/loading/empty/
//!   upmixer-missing banners, mode picker, stage dropdown, engine folder input,
//!   and modal [`open_controls_dialog`] for stage parameters)

use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, AnyWindowHandle, App, AppContext as _, AsyncApp, Context, ElementId, Entity, FontWeight, Global,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, SharedString, StatefulInteractiveElement as _,
    Styled as _, Subscription, Task, TestSupportExt as _, WeakEntity, Window, div, px,
};
use ipc::{ErrorInfo, Method, Profile, Snapshot, SpatialControls, SpatialEngine, SpatialSlider};
use serde_json::{Value, json};
use ui_model::i18n::t;
use ui_model::profile::{AudioEntry, EntryByKey, audio_entries, device_base, entry_of, profiles_of};
use ui_model::spatial::{
    SpatialMode, choice_label, control_label, current_mode, family_label, normalize_folder, registry_folder, stage_for,
    stage_label, stages_in_mode,
};
use ui_model::view::stream::stream_active;

use crate::app::{self, NoticeKind};
use crate::screens::codecs::save_entry;
use crate::theme::{self, ActivePalette as _};
use crate::ui::stream::current_profile;
use crate::ui::{self, BannerKind, ButtonKind, Choice, IconName, dialog, icon};

const CONTROLS_DEBOUNCE_MS: u64 = 400;

fn dev_id(prefix: &str, name: &str, hid: u64) -> ElementId {
    ElementId::Name(SharedString::from(format!("{prefix}-{name}-{hid}")))
}

fn key_hash(key: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in key.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn slider_decimals(step: f64) -> usize {
    if !step.is_finite() || step <= 0.0 || step >= 1.0 {
        return 0;
    }
    let s = format!("{step:.6}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    trimmed.split('.').nth(1).map_or(0, str::len).min(4)
}

/// Snaps a slider reading onto `[min, max]` in increments of `step`, removing
/// `f32` conversion noise before display or IPC serialization.
pub fn snap_slider_value(raw: f64, min: f64, max: f64, step: f64) -> f64 {
    let clamped = raw.clamp(min, max);
    let snapped = if step.is_finite() && step > 0.0 {
        let steps = ((clamped - min) / step).round();
        (min + steps * step).clamp(min, max)
    } else {
        clamped
    };
    let decimals = slider_decimals(step);
    if decimals == 0 {
        snapped.round()
    } else {
        let scale = 10_f64.powi(decimals as i32);
        let rounded = (snapped * scale).round() / scale;
        if rounded == -0.0 { 0.0 } else { rounded }
    }
}

pub fn format_slider_value(val: f64, step: f64) -> String {
    let decimals = slider_decimals(step);
    let v = if val == -0.0 { 0.0 } else { val };
    format!("{v:.decimals$}")
}

fn slider_step_f32(s: &SpatialSlider) -> f32 {
    if s.step.is_finite() && s.step > 0.0 { s.step as f32 } else { 0.05 }
}

fn slider_max_f32(s: &SpatialSlider) -> f32 {
    if s.max > s.min { s.max as f32 } else { (s.min + 1.0) as f32 }
}

fn controls_signature(p: &Profile) -> String {
    format!("{}\n{}\n{}", p.spatial_engine, p.spatial_engine_path, normalize_folder(&p.spatial_engine_registry))
}

fn shown_profile(snap: &Snapshot, entry: &AudioEntry) -> Profile {
    entry.profile.clone().unwrap_or_else(|| device_base(&entry.device, &snap.profiles))
}

// ---------------------------------------------------------------------------
// Shared store: spatial.engines per folder & spatial.controls per profile
// ---------------------------------------------------------------------------

#[derive(Default)]
struct FolderEntry {
    loading: bool,
    list: Vec<SpatialEngine>,
    error: Option<ErrorInfo>,
    epoch: u64,
}

#[derive(Default)]
struct ControlsEntry {
    signature: String,
    loading: bool,
    controls: Option<SpatialControls>,
    error: Option<ErrorInfo>,
    epoch: u64,
}

#[derive(Default)]
pub struct SpatialStore {
    engines: HashMap<String, FolderEntry>,
    controls: HashMap<String, ControlsEntry>,
}

struct SpatialStoreGlobal(Entity<SpatialStore>);

impl Global for SpatialStoreGlobal {}

/// Returns the shared [`SpatialStore`] entity, initializing it lazily on `cx`.
pub fn store(cx: &mut App) -> Entity<SpatialStore> {
    if let Some(g) = cx.try_global::<SpatialStoreGlobal>() {
        return g.0.clone();
    }
    let entity = cx.new(|_| SpatialStore::default());
    cx.set_global(SpatialStoreGlobal(entity.clone()));
    entity
}

/// Returns the shared [`SpatialStore`] if already initialized.
pub fn try_store(cx: &App) -> Option<Entity<SpatialStore>> {
    cx.try_global::<SpatialStoreGlobal>().map(|g| g.0.clone())
}

impl SpatialStore {
    pub fn engines_of(&self, folder: &str) -> (&[SpatialEngine], bool, Option<&ErrorInfo>) {
        let key = normalize_folder(folder);
        match self.engines.get(&key) {
            Some(e) => (if e.error.is_some() { &[] } else { &e.list }, e.loading, e.error.as_ref()),
            None => (&[], false, None),
        }
    }

    pub fn ensure_engines(&mut self, folder: &str, cx: &mut Context<Self>) {
        let key = normalize_folder(folder);
        if self.engines.contains_key(&key) {
            return;
        }
        self.fetch_engines(key, cx);
    }

    pub fn refetch_engines(&mut self, folder: &str, cx: &mut Context<Self>) {
        let key = normalize_folder(folder);
        self.fetch_engines(key, cx);
    }

    fn fetch_engines(&mut self, folder: String, cx: &mut Context<Self>) {
        let slot = self.engines.entry(folder.clone()).or_default();
        slot.epoch = slot.epoch.wrapping_add(1);
        let epoch = slot.epoch;
        slot.loading = true;
        slot.error = None;
        cx.notify();
        let req = app::request::<Vec<SpatialEngine>>(Method::SpatialEngines { path: folder.clone() }, cx);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = req.await;
            let _ = this.update(cx, |this, cx| {
                let Some(slot) = this.engines.get_mut(&folder) else { return };
                if slot.epoch != epoch {
                    return;
                }
                slot.loading = false;
                match result {
                    Ok(list) => {
                        slot.list = list;
                        slot.error = None;
                    }
                    Err(e) => {
                        slot.list.clear();
                        slot.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn controls_of(&self, profile: &str) -> (Option<&SpatialControls>, bool, Option<&ErrorInfo>) {
        match self.controls.get(profile) {
            Some(c) => (c.controls.as_ref(), c.loading, c.error.as_ref()),
            None => (None, false, None),
        }
    }

    pub fn ensure_controls(&mut self, profile: &str, signature: &str, cx: &mut Context<Self>) {
        if profile.is_empty() {
            return;
        }
        if self.controls.get(profile).is_some_and(|c| c.signature == signature) {
            return;
        }
        self.fetch_controls(profile.to_owned(), signature.to_owned(), cx);
    }

    pub fn refetch_controls(&mut self, profile: &str, signature: &str, cx: &mut Context<Self>) {
        if profile.is_empty() {
            return;
        }
        self.fetch_controls(profile.to_owned(), signature.to_owned(), cx);
    }

    pub fn invalidate_controls(&mut self, profile: &str, cx: &mut Context<Self>) {
        if profile.is_empty() {
            return;
        }
        if self.controls.remove(profile).is_some() {
            cx.notify();
        }
    }

    pub fn set_controls_cached(
        &mut self,
        profile: &str,
        signature: &str,
        controls: SpatialControls,
        cx: &mut Context<Self>,
    ) {
        let slot = self.controls.entry(profile.to_owned()).or_default();
        slot.epoch = slot.epoch.wrapping_add(1);
        slot.signature = signature.to_owned();
        slot.loading = false;
        slot.error = None;
        slot.controls = Some(controls);
        cx.notify();
    }

    fn fetch_controls(&mut self, profile: String, signature: String, cx: &mut Context<Self>) {
        let slot = self.controls.entry(profile.clone()).or_default();
        slot.epoch = slot.epoch.wrapping_add(1);
        let epoch = slot.epoch;
        slot.signature = signature;
        slot.loading = true;
        slot.error = None;
        cx.notify();
        let req = app::request::<SpatialControls>(Method::SpatialControls { profile: profile.clone() }, cx);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let result = req.await;
            let _ = this.update(cx, |this, cx| {
                let Some(slot) = this.controls.get_mut(&profile) else { return };
                if slot.epoch != epoch {
                    return;
                }
                slot.loading = false;
                match result {
                    Ok(c) => {
                        slot.controls = Some(c);
                        slot.error = None;
                    }
                    Err(e) => {
                        slot.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

// ---------------------------------------------------------------------------
// Home card spatial badge
// ---------------------------------------------------------------------------

/// The active spatial stage tag shown on a Home device card, or `None` when off.
pub fn spatial_badge(entry: &AudioEntry, cx: &App) -> Option<AnyElement> {
    let p = entry.profile.as_ref()?;
    if !p.spatial_engine {
        return None;
    }
    let folder = registry_folder(p);
    let list = try_store(cx).map(|s| s.read(cx).engines_of(&folder).0.to_vec()).unwrap_or_default();
    let label = match list.iter().find(|e| e.path == p.spatial_engine_path) {
        Some(e) => stage_label(e),
        None => family_label(if p.spatial_engine_path.contains("stft") { "upmixer" } else { "sony" }),
    };
    Some(
        crate::ui::device_picker::tag(label.clone(), cx)
            .id(dev_id("home", "spatial-badge", key_hash(&entry.key)))
            .aria_label(label)
            .test_support()
            .into_any_element(),
    )
}

// ---------------------------------------------------------------------------
// Slider state helper shared by DeviceEffects and SpatialControlsDialog
// ---------------------------------------------------------------------------

struct SliderSlot {
    key: String,
    min: f64,
    max: f64,
    step: f64,
    state: Entity<SliderState>,
    held: Option<f64>,
    _sub: Subscription,
}

fn slider_matches(slots: &[SliderSlot], specs: &[SpatialSlider]) -> bool {
    slots.len() == specs.len()
        && slots
            .iter()
            .zip(specs.iter())
            .all(|(a, b)| a.key == b.key && a.min == b.min && a.max == b.max && a.step == b.step)
}

fn draft_f64(draft: &BTreeMap<String, Value>, key: &str, fallback: f64) -> f64 {
    draft.get(key).and_then(Value::as_f64).unwrap_or(fallback)
}

fn draft_str(draft: &BTreeMap<String, Value>, key: &str, fallback: &str) -> String {
    draft.get(key).and_then(Value::as_str).unwrap_or(fallback).to_owned()
}

// ---------------------------------------------------------------------------
// DeviceEffects: Home card & Flyout quick spatial controls
// ---------------------------------------------------------------------------

/// Spatial mode selector, profile picker, stage dropdown, and inline Upmixer
/// controls shown on Home device cards and in the tray Flyout.
pub struct DeviceEffects {
    /// Fixed device key lookup on Home; `None` in the Flyout (follows `current_profile`).
    entry_by_key: Option<EntryByKey>,
    id_prefix: &'static str,
    saving: bool,
    controls_saving: bool,
    controls_profile: String,
    controls_sig: String,
    draft: BTreeMap<String, Value>,
    debounce_task: Option<Task<()>>,
    sliders: Vec<SliderSlot>,
    _subs: Vec<Subscription>,
}

impl DeviceEffects {
    /// Device effects bound to one Home card's `AudioEntry` key.
    pub fn for_device(key: String, cx: &mut Context<Self>) -> DeviceEffects {
        Self::build(Some(key), "home-spatial", cx)
    }

    /// Device effects following the active Flyout device.
    pub fn active(cx: &mut Context<Self>) -> DeviceEffects {
        Self::build(None, "flyout-spatial", cx)
    }

    fn build(key: Option<String>, id_prefix: &'static str, cx: &mut Context<Self>) -> DeviceEffects {
        let core = app::core(cx);
        let spatial = store(cx);
        let subs = vec![cx.observe(&core, |_, _, cx| cx.notify()), cx.observe(&spatial, |_, _, cx| cx.notify())];
        DeviceEffects {
            entry_by_key: key.map(EntryByKey::new),
            id_prefix,
            saving: false,
            controls_saving: false,
            controls_profile: String::new(),
            controls_sig: String::new(),
            draft: BTreeMap::new(),
            debounce_task: None,
            sliders: Vec::new(),
            _subs: subs,
        }
    }

    fn entry(&mut self, snap: &Snapshot) -> Option<AudioEntry> {
        let entries = audio_entries(snap);
        if let Some(by_key) = &mut self.entry_by_key {
            return by_key.get(&entries).cloned();
        }
        if snap.stream.broadcast.is_some() && stream_active(snap.stream.state) {
            return None;
        }
        entry_of(&entries, current_profile(snap)).cloned()
    }

    fn apply_profile_edit(&mut self, entry: &AudioEntry, edit: impl FnOnce(&mut Profile), cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        cx.notify();
        let task = save_entry(entry, edit, cx);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let saved = task.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                if let Some(name) = saved {
                    store(cx).update(cx, |st, cx| st.invalidate_controls(&name, cx));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_mode(&mut self, next: SpatialMode, entry: &AudioEntry, cx: &mut Context<Self>) {
        let folder = entry.profile.as_ref().map(registry_folder).unwrap_or_default();
        let spatial = store(cx);
        let list = spatial.read(cx).engines_of(&folder).0.to_vec();
        let probe = entry.profile.clone().unwrap_or_else(ui_model::profile::new_profile);
        let picked_path = match next {
            SpatialMode::Off => None,
            SpatialMode::Sony | SpatialMode::Upmixer => {
                let Some(stage) = stage_for(&list, &probe, next) else {
                    return;
                };
                Some(stage.path.clone())
            }
        };
        self.apply_profile_edit(
            entry,
            move |p| match picked_path {
                None => p.spatial_engine = false,
                Some(path) => {
                    p.spatial_engine = true;
                    p.spatial_engine_path = path;
                }
            },
            cx,
        );
    }

    fn choose_stage(&mut self, path: String, entry: &AudioEntry, cx: &mut Context<Self>) {
        if path.is_empty() {
            return;
        }
        self.apply_profile_edit(
            entry,
            move |p| {
                p.spatial_engine = true;
                p.spatial_engine_path = path;
            },
            cx,
        );
    }

    fn schedule_controls_write(&mut self, cx: &mut Context<Self>) {
        let profile = self.controls_profile.clone();
        if profile.is_empty() || self.draft.is_empty() {
            return;
        }
        let sig = self.controls_sig.clone();
        self.debounce_task = Some(cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            cx.background_executor().timer(Duration::from_millis(CONTROLS_DEBOUNCE_MS)).await;
            let req = this.update(cx, |this, cx| {
                if this.controls_profile != profile || this.draft.is_empty() {
                    return None;
                }
                this.controls_saving = true;
                let values = this.draft.clone();
                cx.notify();
                Some(app::run(
                    app::request::<Option<SpatialControls>>(
                        Method::SpatialSetControls { profile: profile.clone(), values: values.clone() },
                        cx,
                    ),
                    cx,
                ))
            });
            let Ok(Some(task)) = req else { return };
            let saved = task.await;
            let _ = this.update(cx, |this, cx| {
                this.controls_saving = false;
                if let Some(updated) = saved {
                    this.draft.clear();
                    match updated {
                        Some(controls) => {
                            store(cx).update(cx, |st, cx| st.set_controls_cached(&profile, &sig, controls, cx));
                        }
                        None => {
                            store(cx).update(cx, |st, cx| st.refetch_controls(&profile, &sig, cx));
                        }
                    }
                }
                cx.notify();
            });
        }));
    }

    fn sync_sliders(&mut self, specs: &[SpatialSlider], cx: &mut Context<Self>) {
        if slider_matches(&self.sliders, specs) {
            return;
        }
        self.sliders = specs
            .iter()
            .enumerate()
            .map(|(idx, s)| {
                let (min, max, step) = (s.min, s.max, s.step);
                let val = draft_f64(&self.draft, &s.key, s.value);
                let key = s.key.clone();
                let state = cx.new(|_| {
                    SliderState::new()
                        .min(min as f32)
                        .max(slider_max_f32(s))
                        .step(slider_step_f32(s))
                        .default_value(val as f32)
                });
                let sub = cx.subscribe(&state, move |this: &mut Self, _, ev: &SliderEvent, cx| match ev {
                    SliderEvent::Change(v) => {
                        let snapped = snap_slider_value(f64::from(v.end()), min, max, step);
                        if let Some(slot) = this.sliders.get_mut(idx) {
                            slot.held = Some(snapped);
                        }
                        this.draft.insert(key.clone(), json!(snapped));
                        cx.notify();
                    }
                    SliderEvent::Release(v) => {
                        let held = this.sliders.get_mut(idx).and_then(|slot| slot.held.take());
                        let snapped = held.unwrap_or_else(|| snap_slider_value(f64::from(v.end()), min, max, step));
                        this.draft.insert(key.clone(), json!(snapped));
                        this.schedule_controls_write(cx);
                        cx.notify();
                    }
                });
                SliderSlot { key: s.key.clone(), min, max, step, state, held: None, _sub: sub }
            })
            .collect();
    }
}

impl Render for DeviceEffects {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snap) = app::core(cx).read(cx).snap().cloned() else { return div().into_any_element() };
        let Some(entry) = self.entry(&snap) else { return div().into_any_element() };
        let profile = entry.profile.as_ref();
        let profile_name = profile.map(|p| p.name.as_str()).unwrap_or("");
        let folder = profile.map(registry_folder).unwrap_or_default();

        let spatial = store(cx);
        spatial.update(cx, |st, cx| st.ensure_engines(&folder, cx));
        let (list_owned, loading, _) = {
            let st = spatial.read(cx);
            let (l, loading, _) = st.engines_of(&folder);
            (l.to_vec(), loading, ())
        };

        let probe = shown_profile(&snap, &entry);
        let mode = profile.map_or(SpatialMode::Off, |p| current_mode(p, &list_owned));
        let sony_avail = stage_for(&list_owned, &probe, SpatialMode::Sony).is_some();
        let upmixer_avail = stage_for(&list_owned, &probe, SpatialMode::Upmixer).is_some();
        let busy = self.saving || loading;

        let hid = key_hash(&entry.key);
        let prefix = self.id_prefix;

        let mode_choices = vec![
            Choice::new(SpatialMode::Sony, t("profile.spatial_sony")).disabled(busy || !sony_avail),
            Choice::new(SpatialMode::Upmixer, t("profile.spatial_upmixer")).disabled(busy || !upmixer_avail),
            Choice::new(SpatialMode::Off, t("profile.spatial_off")).disabled(self.saving),
        ];

        let entry_for_mode = entry.clone();
        let mode_picker = div().min_w_0().max_w_full().child(ui::segmented(
            dev_id(prefix, "mode", hid),
            &mode,
            mode_choices,
            cx.listener(move |this, next: &SpatialMode, _, cx| {
                this.choose_mode(*next, &entry_for_mode, cx);
            }),
        ));

        let mine: Vec<&Profile> =
            profiles_of(&snap.profiles, &entry.address).into_iter().filter(|p| p.le_audio == entry.le_audio).collect();
        let profile_pick = (mine.len() > 1).then(|| {
            let cur = profile_name.to_owned();
            let cur_cmp = cur.clone();
            let choices: Vec<Choice<String>> =
                mine.iter().map(|p| Choice::new(p.name.clone(), p.name.clone())).collect();
            div().child(ui::select_labelled(
                dev_id(prefix, "profile", hid),
                t("ui.home.profile"),
                &cur,
                choices,
                self.saving,
                move |name: &String, _, cx| {
                    if !name.is_empty() && *name != cur_cmp {
                        app::send(Method::ProfileSetActive { name: name.clone() }, cx);
                    }
                },
            ))
        });

        let stages = stages_in_mode(&list_owned, mode);
        let stage_pick = (stages.len() > 1).then(|| {
            let cur_path = profile.map(|p| p.spatial_engine_path.clone()).unwrap_or_default();
            let choices: Vec<Choice<String>> =
                stages.iter().map(|e| Choice::new(e.path.clone(), stage_label(e))).collect();
            let entry_for_stage = entry.clone();
            let p = *cx.palette();
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(theme::S2)
                .min_w_0()
                .child(
                    div()
                        .text_size(theme::FS_SMALL)
                        .text_color(p.text_2)
                        .child(ui::display_text(t("profile.spatial_stage"))),
                )
                .child(ui::select_labelled(
                    dev_id(prefix, "stage", hid),
                    t("profile.spatial_stage"),
                    &cur_path,
                    choices,
                    busy,
                    cx.listener(move |this, path: &String, _, cx| {
                        this.choose_stage(path.clone(), &entry_for_stage, cx);
                    }),
                ))
        });

        // Inline controls appear only while Upmixer is active on a saved profile
        let controls_block = if mode == SpatialMode::Upmixer && !profile_name.is_empty() {
            let sig = profile.map(controls_signature).unwrap_or_default();
            if self.controls_profile != profile_name || self.controls_sig != sig {
                self.controls_profile = profile_name.to_owned();
                self.controls_sig = sig.clone();
                self.draft.clear();
                self.debounce_task = None;
                self.sliders.clear();
            }
            spatial.update(cx, |st, cx| st.ensure_controls(profile_name, &sig, cx));

            let (controls_opt, _, controls_err) = {
                let st = spatial.read(cx);
                let (c, l, e) = st.controls_of(profile_name);
                (c.cloned(), l, e.cloned())
            };

            let err_banner = controls_err.as_ref().map(|e| {
                let pname = profile_name.to_owned();
                let psig = sig.clone();
                let retry = ui::button(
                    dev_id(prefix, "controls-retry", hid),
                    t("profile.spatial_engine_retry"),
                    ButtonKind::Subtle,
                )
                .small()
                .icon(icon(IconName::ArrowSync))
                .on_click(move |_, _, cx| {
                    store(cx).update(cx, |st, cx| st.refetch_controls(&pname, &psig, cx));
                });
                ui::banner_keyed(
                    dev_id(prefix, "controls-err", hid),
                    BannerKind::Error,
                    None,
                    Some(
                        div()
                            .child(ui::text(ui_model::t!("spatial.controls_failed", app::error_text(e))))
                            .into_any_element(),
                    ),
                    Some(retry.into_any_element()),
                    None,
                    cx,
                )
            });

            if let Some(c) = controls_opt.as_ref().filter(|c| c.supported && !c.sliders.is_empty()) {
                self.sync_sliders(&c.sliders, cx);
            } else if !self.sliders.is_empty() {
                self.sliders.clear();
            }

            let p = *cx.palette();
            let controls_body = controls_opt.map(|c| {
                let mut col = div().flex().flex_col().gap(theme::S2).min_w_0();
                for s in &c.selects {
                    let label = control_label(&s.key, &s.label);
                    let cur = draft_str(&self.draft, &s.key, &s.value);
                    let choices: Vec<Choice<String>> =
                        s.options.iter().map(|o| Choice::new(o.clone(), choice_label(o))).collect();
                    let sel_key = s.key.clone();
                    let sel_id = dev_id(prefix, &format!("sel-{}", s.key), hid);
                    col = col.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(theme::S2)
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(theme::FS_SMALL)
                                    .text_color(p.text_2)
                                    .child(ui::display_text(label.clone())),
                            )
                            .child(ui::select_labelled(
                                sel_id,
                                label,
                                &cur,
                                choices,
                                self.controls_saving,
                                cx.listener(move |this, v: &String, _, cx| {
                                    this.draft.insert(sel_key.clone(), json!(v));
                                    this.schedule_controls_write(cx);
                                    cx.notify();
                                }),
                            )),
                    );
                }
                if c.supported {
                    for (idx, s) in c.sliders.iter().enumerate() {
                        let Some(slot) = self.sliders.get(idx) else { continue };
                        let shown = slot.held.unwrap_or_else(|| draft_f64(&self.draft, &s.key, s.value));
                        let snapped = snap_slider_value(shown, slot.min, slot.max, slot.step);
                        if slot.held.is_none() {
                            let cur_f64 = snap_slider_value(
                                f64::from(slot.state.read(cx).value().end()),
                                slot.min,
                                slot.max,
                                slot.step,
                            );
                            if (cur_f64 - snapped).abs() > 1e-6 {
                                slot.state.update(cx, |st, cx| st.set_value(snapped as f32, window, cx));
                            }
                        }
                        let label = control_label(&s.key, &s.label);
                        col = col.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .min_w_0()
                                .child(
                                    div()
                                        .flex()
                                        .items_baseline()
                                        .justify_between()
                                        .gap(theme::S2)
                                        .child(
                                            div()
                                                .min_w_0()
                                                .text_size(theme::FS_SMALL)
                                                .text_color(p.text_2)
                                                .child(ui::display_text(label.clone())),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(theme::FS_SMALL)
                                                .text_color(p.text_2)
                                                .child(format_slider_value(snapped, slot.step)),
                                        ),
                                )
                                .child(
                                    Slider::new(&slot.state).disabled(self.controls_saving).accessibility_label(label),
                                ),
                        );
                    }
                }
                col
            });

            (err_banner.is_some() || controls_body.is_some())
                .then(|| div().flex().flex_col().gap(theme::S2).min_w_0().children(err_banner).children(controls_body))
        } else {
            self.controls_profile.clear();
            self.controls_sig.clear();
            self.draft.clear();
            self.debounce_task = None;
            self.sliders.clear();
            None
        };

        div()
            .flex()
            .flex_col()
            .gap(theme::S2)
            .min_w_0()
            .pt(theme::S1)
            .border_t_1()
            .border_color(cx.palette().border)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(theme::S2)
                    .min_w_0()
                    .child(mode_picker)
                    .children(profile_pick),
            )
            .children(stage_pick)
            .children(controls_block)
            .into_any_element()
    }
}

// ---------------------------------------------------------------------------
// SpatialStage: full Codecs screen configuration section
// ---------------------------------------------------------------------------

/// Spatial engine configuration section inside a device's Codecs card.
pub struct SpatialStage {
    key: String,
    entry_by_key: EntryByKey,
    saving: bool,
    folder_input: Entity<InputState>,
    last_registry: String,
    _subs: Vec<Subscription>,
}

impl SpatialStage {
    pub fn new(key: String, window: &mut Window, cx: &mut Context<Self>) -> SpatialStage {
        let core = app::core(cx);
        let spatial = store(cx);
        let entry_by_key = EntryByKey::new(key.clone());
        let initial_reg = core
            .read(cx)
            .snap()
            .and_then(|snap| {
                let entries = audio_entries(snap);
                entries.iter().find(|e| e.key == key).map(|e| shown_profile(snap, e).spatial_engine_registry)
            })
            .unwrap_or_default();
        let reg_init = initial_reg.clone();
        let folder_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(reg_init, window, cx);
            s
        });
        let subs = vec![
            cx.observe(&core, |_, _, cx| cx.notify()),
            cx.observe(&spatial, |_, _, cx| cx.notify()),
            cx.subscribe(&folder_input, |this: &mut Self, _, ev: &InputEvent, cx| match ev {
                InputEvent::Change => cx.notify(),
                InputEvent::PressEnter { .. } => this.save_folder_from_input(cx),
                _ => {}
            }),
        ];
        SpatialStage { key, entry_by_key, saving: false, folder_input, last_registry: initial_reg, _subs: subs }
    }

    fn entry(&mut self, snap: &Snapshot) -> Option<AudioEntry> {
        self.entry_by_key.get(&audio_entries(snap)).cloned()
    }

    fn apply(&mut self, entry: &AudioEntry, edit: impl FnOnce(&mut Profile), cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        self.saving = true;
        cx.notify();
        let task = save_entry(entry, edit, cx);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let saved = task.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                if let Some(name) = saved {
                    store(cx).update(cx, |st, cx| st.invalidate_controls(&name, cx));
                    app::notify(t("profile.spatial_engine_saved"), NoticeKind::Info, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn choose_mode(&mut self, next: SpatialMode, entry: &AudioEntry, profile: &Profile, cx: &mut Context<Self>) {
        if next == SpatialMode::Off {
            self.apply(entry, |p| p.spatial_engine = false, cx);
            return;
        }
        let folder = registry_folder(profile);
        let list = store(cx).read(cx).engines_of(&folder).0.to_vec();
        let Some(stage) = stage_for(&list, profile, next) else { return };
        let path = stage.path.clone();
        self.apply(
            entry,
            move |p| {
                p.spatial_engine = true;
                p.spatial_engine_path = path;
            },
            cx,
        );
    }

    fn choose_stage(&mut self, path: String, entry: &AudioEntry, profile: &Profile, cx: &mut Context<Self>) {
        let folder = registry_folder(profile);
        let found = store(cx).read(cx).engines_of(&folder).0.iter().any(|e| e.path == path);
        if !found {
            return;
        }
        self.apply(
            entry,
            move |p| {
                p.spatial_engine = true;
                p.spatial_engine_path = path;
            },
            cx,
        );
    }

    fn save_folder(&mut self, value: &str, entry: &AudioEntry, profile: &Profile, cx: &mut Context<Self>) {
        let next = normalize_folder(value);
        if next == normalize_folder(&profile.spatial_engine_registry) {
            return;
        }
        self.apply(entry, move |p| p.spatial_engine_registry = next, cx);
    }

    fn save_folder_from_input(&mut self, cx: &mut Context<Self>) {
        let Some(snap) = app::core(cx).read(cx).snap().cloned() else { return };
        let Some(entry) = self.entry(&snap) else { return };
        let profile = shown_profile(&snap, &entry);
        let raw = self.folder_input.read(cx).value().to_string();
        self.save_folder(&raw, &entry, &profile, cx);
    }
}

impl Render for SpatialStage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snap) = app::core(cx).read(cx).snap().cloned() else { return div().into_any_element() };
        let Some(entry) = self.entry(&snap) else { return div().into_any_element() };
        let profile = shown_profile(&snap, &entry);
        if profile.spatial_engine_registry != self.last_registry {
            self.last_registry = profile.spatial_engine_registry.clone();
            let reg = self.last_registry.clone();
            self.folder_input.update(cx, |s, cx| s.set_value(reg, window, cx));
        }

        let folder = registry_folder(&profile);
        let spatial = store(cx);
        spatial.update(cx, |st, cx| st.ensure_engines(&folder, cx));
        let (list, loading, failure) = {
            let st = spatial.read(cx);
            let (l, loading, err) = st.engines_of(&folder);
            (l.to_vec(), loading, err.cloned())
        };

        let hid = key_hash(&self.key);
        let p = *cx.palette();
        let busy = self.saving || loading;
        let sony_avail = stage_for(&list, &profile, SpatialMode::Sony).is_some();
        let upmixer_avail = stage_for(&list, &profile, SpatialMode::Upmixer).is_some();
        let mode = current_mode(&profile, &list);
        let stages = stages_in_mode(&list, mode);

        let err_banner = failure.as_ref().map(|e| {
            let retry_folder = folder.clone();
            let retry = ui::button(("stage-retry", hid), t("profile.spatial_engine_retry"), ButtonKind::Subtle)
                .icon(icon(IconName::ArrowSync))
                .on_click(move |_, _, cx| {
                    store(cx).update(cx, |st, cx| st.refetch_engines(&retry_folder, cx));
                });
            ui::banner_keyed(
                ("stage-err", hid),
                BannerKind::Error,
                None,
                Some(
                    div()
                        .child(ui::text(ui_model::t!("profile.spatial_engine_failed", app::error_text(e))))
                        .into_any_element(),
                ),
                Some(retry.into_any_element()),
                None,
                cx,
            )
        });

        let modes = vec![
            Choice::new(SpatialMode::Sony, t("profile.spatial_sony")).disabled(busy || !sony_avail),
            Choice::new(SpatialMode::Upmixer, t("profile.spatial_upmixer")).disabled(busy || !upmixer_avail),
            Choice::new(SpatialMode::Off, t("profile.spatial_off")).disabled(self.saving),
        ];

        let (entry_m, prof_m) = (entry.clone(), profile.clone());
        let mode_picker = ui::segmented(
            ("stage-mode", hid),
            &mode,
            modes,
            cx.listener(move |this, next: &SpatialMode, _, cx| {
                this.choose_mode(*next, &entry_m, &prof_m, cx);
            }),
        );

        let empty_hint =
            (!loading && failure.is_none() && list.is_empty()).then(|| ui::hint(t("profile.spatial_engine_none"), cx));
        let upmixer_missing = (!loading && failure.is_none() && !list.is_empty() && !upmixer_avail).then(|| {
            let msg = t("profile.spatial_upmixer_missing");
            ui::banner_keyed(
                ("stage-upmixer-missing", hid),
                BannerKind::Warn,
                None,
                Some(div().child(ui::text(msg.clone())).into_any_element()),
                None,
                None,
                cx,
            )
            .aria_label(msg)
            .test_support()
        });

        let stage_field = (mode != SpatialMode::Off).then(|| {
            let cur_path = stage_for(&list, &profile, mode).map(|e| e.path.clone()).unwrap_or_default();
            let choices: Vec<Choice<String>> =
                stages.iter().map(|e| Choice::new(e.path.clone(), e.label.clone())).collect();
            let (entry_s, prof_s) = (entry.clone(), profile.clone());
            ui::field_stacked(
                t("profile.spatial_engine_stage"),
                stages.is_empty().then(|| t("profile.spatial_engine_none").into()),
                None,
                ui::select_labelled(
                    ("stage-pick", hid),
                    t("profile.spatial_engine_stage"),
                    &cur_path,
                    choices,
                    busy || stages.is_empty(),
                    cx.listener(move |this, path: &String, _, cx| {
                        this.choose_stage(path.clone(), &entry_s, &prof_s, cx);
                    }),
                ),
                cx,
            )
        });

        let folder_text = self.folder_input.read(cx).value().to_string();
        let folder_changed = normalize_folder(&folder_text) != normalize_folder(&profile.spatial_engine_registry);
        let folder_hint = if folder_text.trim().is_empty() {
            t("profile.spatial_engine_registry_empty")
        } else {
            t("profile.spatial_engine_registry_hint")
        };
        let (entry_f1, prof_f1, ft1) = (entry.clone(), profile.clone(), folder_text.clone());
        let (entry_f2, prof_f2) = (entry.clone(), profile.clone());
        let folder_field = ui::field_stacked(
            t("profile.spatial_engine_registry"),
            Some(folder_hint.into()),
            None,
            ui::inline()
                .child(
                    div().flex_1().min_w(px(220.)).child(
                        Input::new(&self.folder_input)
                            .disabled(self.saving)
                            .aria_label(t("profile.spatial_engine_registry")),
                    ),
                )
                .child(
                    ui::button(("stage-folder-save", hid), t("profile.spatial_engine_folder_save"), ButtonKind::Subtle)
                        .disabled(self.saving || !folder_changed)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_folder(&ft1, &entry_f1, &prof_f1, cx);
                        })),
                )
                .child(
                    ui::button(
                        ("stage-folder-default", hid),
                        t("profile.spatial_engine_folder_default"),
                        ButtonKind::Subtle,
                    )
                    .disabled(self.saving)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.last_registry.clear();
                        this.folder_input.update(cx, |s, cx| s.set_value("", window, cx));
                        this.save_folder("", &entry_f2, &prof_f2, cx);
                    })),
                ),
            cx,
        );

        let controls_btn = (profile.spatial_engine && !profile.name.is_empty()).then(|| {
            let pname = profile.name.clone();
            let psig = controls_signature(&profile);
            div().child(
                ui::button(("stage-controls-open", hid), t("spatial.controls_open"), ButtonKind::Subtle).on_click(
                    move |_, window, cx| {
                        open_controls_dialog(pname.clone(), psig.clone(), window, cx);
                    },
                ),
            )
        });

        div()
            .flex()
            .flex_col()
            .gap(theme::S3)
            .pt(theme::S3)
            .mt(theme::S2)
            .border_t_1()
            .border_color(p.border)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(theme::S1)
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(ui::text(t("profile.spatial_engine"))))
                    .child(ui::hint(t("profile.spatial_engine_hint"), cx)),
            )
            .children(err_banner)
            .when(loading, |d| d.child(ui::hint(t("profile.spatial_engine_loading"), cx)))
            .child(mode_picker)
            .children(empty_hint)
            .children(upmixer_missing)
            .children(stage_field)
            .child(folder_field)
            .children(controls_btn)
            .into_any_element()
    }
}

// ---------------------------------------------------------------------------
// SpatialControlsDialog: modal editor for stage sliders and selects
// ---------------------------------------------------------------------------

struct SpatialControlsDialog {
    profile: String,
    signature: String,
    loading: bool,
    saving: bool,
    controls: Option<SpatialControls>,
    error: Option<ErrorInfo>,
    draft: BTreeMap<String, Value>,
    sliders: Vec<SliderSlot>,
}

impl SpatialControlsDialog {
    fn new(profile: String, signature: String, cx: &mut Context<Self>) -> SpatialControlsDialog {
        let mut this = SpatialControlsDialog {
            profile,
            signature,
            loading: true,
            saving: false,
            controls: None,
            error: None,
            draft: BTreeMap::new(),
            sliders: Vec::new(),
        };
        this.load(cx);
        this
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.error = None;
        let profile = self.profile.clone();
        let req = app::request::<SpatialControls>(Method::SpatialControls { profile }, cx);
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let res = req.await;
            let _ = this.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(c) => {
                        this.error = None;
                        this.sync_sliders(&c.sliders, cx);
                        this.controls = Some(c);
                    }
                    Err(e) => {
                        this.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn sync_sliders(&mut self, specs: &[SpatialSlider], cx: &mut Context<Self>) {
        self.sliders = specs
            .iter()
            .enumerate()
            .map(|(idx, s)| {
                let (min, max, step) = (s.min, s.max, s.step);
                let val = draft_f64(&self.draft, &s.key, s.value);
                let key = s.key.clone();
                let state = cx.new(|_| {
                    SliderState::new()
                        .min(min as f32)
                        .max(slider_max_f32(s))
                        .step(slider_step_f32(s))
                        .default_value(val as f32)
                });
                let sub = cx.subscribe(&state, move |this: &mut Self, _, ev: &SliderEvent, cx| match ev {
                    SliderEvent::Change(v) => {
                        let snapped = snap_slider_value(f64::from(v.end()), min, max, step);
                        if let Some(slot) = this.sliders.get_mut(idx) {
                            slot.held = Some(snapped);
                        }
                        this.draft.insert(key.clone(), json!(snapped));
                        cx.notify();
                    }
                    SliderEvent::Release(v) => {
                        let held = this.sliders.get_mut(idx).and_then(|slot| slot.held.take());
                        let snapped = held.unwrap_or_else(|| snap_slider_value(f64::from(v.end()), min, max, step));
                        this.draft.insert(key.clone(), json!(snapped));
                        cx.notify();
                    }
                });
                SliderSlot { key: s.key.clone(), min, max, step, state, held: None, _sub: sub }
            })
            .collect();
    }

    fn save(&mut self, window_handle: AnyWindowHandle, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(c) = &self.controls else {
            let _ = window_handle.update(cx, |_, w, cx| w.close_dialog(cx));
            return;
        };
        let mut values: BTreeMap<String, Value> = BTreeMap::new();
        for s in &c.sliders {
            let val = snap_slider_value(draft_f64(&self.draft, &s.key, s.value), s.min, s.max, s.step);
            values.insert(s.key.clone(), json!(val));
        }
        for s in &c.selects {
            values.insert(s.key.clone(), json!(draft_str(&self.draft, &s.key, &s.value)));
        }
        if values.is_empty() {
            let _ = window_handle.update(cx, |_, w, cx| w.close_dialog(cx));
            return;
        }
        self.saving = true;
        cx.notify();
        cx.refresh_windows();
        let profile = self.profile.clone();
        let signature = self.signature.clone();
        let task = app::run(
            app::request::<Option<SpatialControls>>(
                Method::SpatialSetControls { profile: profile.clone(), values },
                cx,
            ),
            cx,
        );
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let res = task.await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                if let Some(updated) = res {
                    match updated {
                        Some(controls) => {
                            store(cx).update(cx, |st, cx| st.set_controls_cached(&profile, &signature, controls, cx));
                        }
                        None => {
                            store(cx).update(cx, |st, cx| st.refetch_controls(&profile, &signature, cx));
                        }
                    }
                    app::notify(t("spatial.controls_saved"), NoticeKind::Info, cx);
                    let _ = window_handle.update(cx, |_, w, cx| w.close_dialog(cx));
                } else {
                    cx.notify();
                }
                cx.refresh_windows();
            });
        })
        .detach();
    }
}

impl Render for SpatialControlsDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = *cx.palette();
        let err_banner = self.error.as_ref().map(|e| {
            ui::banner(
                BannerKind::Error,
                None,
                Some(
                    div()
                        .child(ui::text(ui_model::t!("spatial.controls_failed", app::error_text(e))))
                        .into_any_element(),
                ),
                None,
                None,
                cx,
            )
        });
        let loading = self.loading.then(|| ui::hint(t("spatial.controls_loading"), cx));
        let body = self.controls.as_ref().map(|c| {
            let mut col = div().flex().flex_col().gap(theme::S3).min_w_0();
            if !c.supported {
                col = col.child(ui::hint(t("spatial.controls_none"), cx));
            }
            for (idx, s) in c.sliders.iter().enumerate() {
                let Some(slot) = self.sliders.get(idx) else { continue };
                let shown = slot.held.unwrap_or_else(|| draft_f64(&self.draft, &s.key, s.value));
                let snapped = snap_slider_value(shown, slot.min, slot.max, slot.step);
                if slot.held.is_none() {
                    let cur_f64 =
                        snap_slider_value(f64::from(slot.state.read(cx).value().end()), slot.min, slot.max, slot.step);
                    if (cur_f64 - snapped).abs() > 1e-6 {
                        slot.state.update(cx, |st, cx| st.set_value(snapped as f32, window, cx));
                    }
                }
                let label = control_label(&s.key, &s.label);
                col = col.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(theme::S1)
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .justify_between()
                                .gap(theme::S3)
                                .child(div().min_w_0().child(ui::text(label.clone())))
                                .child(
                                    div()
                                        .flex_none()
                                        .text_color(p.text_2)
                                        .child(format_slider_value(snapped, slot.step)),
                                ),
                        )
                        .child(Slider::new(&slot.state).disabled(self.saving).accessibility_label(label)),
                );
            }
            for s in &c.selects {
                let label = control_label(&s.key, &s.label);
                let cur = draft_str(&self.draft, &s.key, &s.value);
                let choices: Vec<Choice<String>> =
                    s.options.iter().map(|o| Choice::new(o.clone(), choice_label(o))).collect();
                let sel_key = s.key.clone();
                col = col.child(ui::field(
                    label.clone(),
                    None,
                    None,
                    ui::select_labelled(
                        SharedString::from(format!("dialog-spatial-sel-{}", s.key)),
                        label,
                        &cur,
                        choices,
                        self.saving,
                        cx.listener(move |this, v: &String, _, cx| {
                            this.draft.insert(sel_key.clone(), json!(v));
                            cx.notify();
                        }),
                    ),
                    cx,
                ));
            }
            col
        });

        div().flex().flex_col().gap(theme::S3).min_w_0().children(err_banner).children(loading).children(body)
    }
}

/// Opens the modal stage parameters dialog (`spatial.controls` / `spatial.set_controls`).
pub fn open_controls_dialog(profile: String, signature: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| SpatialControlsDialog::new(profile, signature, cx));
    let vq = view.clone();
    let vb = view.clone();
    let vc = view;
    dialog::show(
        move |_, cx| {
            let saving = vq.read(cx).saving;
            dialog::Question::new(t("spatial.controls")).confirm(t("modal.save")).cancel(t("modal.cancel")).busy(saving)
        },
        move |_, _| vb.clone().into_any_element(),
        move |window, cx| {
            let handle = window.window_handle();
            vc.update(cx, |dlg, cx| dlg.save(handle, cx));
        },
        window,
        cx,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snaps_and_formats_slider_steps_cleanly() {
        assert_eq!(snap_slider_value(0.30000001192092896, 0.0, 1.0, 0.05), 0.3);
        assert_eq!(snap_slider_value(0.57, 0.0, 1.0, 0.05), 0.55);
        assert_eq!(snap_slider_value(1.4, 0.0, 1.0, 0.05), 1.0);
        assert_eq!(snap_slider_value(-0.2, 0.0, 1.0, 0.05), 0.0);
        assert_eq!(format_slider_value(0.3, 0.05), "0.30");
        assert_eq!(format_slider_value(12.0, 1.0), "12");
    }
}

#[cfg(test)]
mod interaction_tests;
