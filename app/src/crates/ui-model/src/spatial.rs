//! The spatial engine chain (the XM6 360 stages): mode selection (Sony,
//! Upmixer, Off), stage resolution within a family, folder normalization, and
//! display labels for stages, families, controls and choices.

use ipc::{Profile, SpatialEngine};

use crate::i18n::t;

/// What the spatial effect runs: a family of stages, or nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SpatialMode {
    Sony,
    Upmixer,
    Off,
}

impl SpatialMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SpatialMode::Sony => "sony",
            SpatialMode::Upmixer => "upmixer",
            SpatialMode::Off => "off",
        }
    }
}

/// A folder as the core takes it: without surrounding quotes, and with the
/// doubled separators of an escaped path (`"C:\\engines"`) collapsed to
/// single (`"C:\engines"`). A UNC path keeps its leading `\\`.
pub fn normalize_folder(folder: &str) -> String {
    let text = folder.trim();
    let text = text.strip_prefix('"').unwrap_or(text);
    let text = text.strip_suffix('"').unwrap_or(text);
    let unc = text.starts_with(r"\\");
    let body = if unc { &text[2..] } else { text };
    let mut out = String::with_capacity(text.len());
    if unc {
        out.push_str(r"\\");
    }
    for c in body.chars() {
        if c == '\\' && out.ends_with('\\') {
            continue;
        }
        out.push(c);
    }
    out
}

/// The folder a profile's engines are listed in: the chosen folder, else empty
/// (the core's own engines folder).
pub fn registry_folder(p: &Profile) -> String {
    normalize_folder(&p.spatial_engine_registry)
}

/// Whether `engine` belongs to `family`: an engine without a family is treated
/// as a Sony stage (the first registries carried no `family` field).
pub fn in_family(engine: &SpatialEngine, family: SpatialMode) -> bool {
    match family {
        SpatialMode::Upmixer => engine.family == "upmixer",
        SpatialMode::Sony => engine.family == "sony" || engine.family.is_empty(),
        SpatialMode::Off => false,
    }
}

/// The stage of `family` to run: the one the profile already names when it
/// belongs to `family`, else the first stage in `family`.
pub fn stage_for<'a>(
    engines: &'a [SpatialEngine],
    profile: &Profile,
    family: SpatialMode,
) -> Option<&'a SpatialEngine> {
    if family == SpatialMode::Off {
        return None;
    }
    let mut first: Option<&'a SpatialEngine> = None;
    for e in engines.iter().filter(|e| in_family(e, family)) {
        if e.path == profile.spatial_engine_path {
            return Some(e);
        }
        if first.is_none() {
            first = Some(e);
        }
    }
    first
}

/// What mode the profile runs now (when `spatial_engine` is true and the stage
/// list has not arrived or no longer contains its path, it reads as Sony
/// unless an entry with that path belongs to `upmixer`).
pub fn current_mode(profile: &Profile, engines: &[SpatialEngine]) -> SpatialMode {
    if !profile.spatial_engine {
        return SpatialMode::Off;
    }
    match engines.iter().find(|e| e.path == profile.spatial_engine_path) {
        Some(e) if e.family == "upmixer" => SpatialMode::Upmixer,
        _ => SpatialMode::Sony,
    }
}

/// All stages belonging to `mode` (empty for [`SpatialMode::Off`]).
pub fn stages_in_mode(engines: &[SpatialEngine], mode: SpatialMode) -> Vec<&SpatialEngine> {
    if mode == SpatialMode::Off {
        return Vec::new();
    }
    engines.iter().filter(|e| in_family(e, mode)).collect()
}

fn known_stage_name(part: &str) -> Option<&'static str> {
    match part {
        "sony-native-reference" => Some("Sony — المرجع القياسي"),
        "personal-hpp-ba" => Some("Sony XM6 BA"),
        "personal-hpp-no-ba" => Some("Sony HPP (بدون تصحيح)"),
        "personal-hps" => Some("Sony HPS"),
        "experimental-stft" => Some("Upmixer"),
        _ => None,
    }
}

/// The name a stage reads in the picker: known XM6 folder names get their
/// concise label, otherwise the stage manifest's own label.
pub fn stage_label(engine: &SpatialEngine) -> String {
    if let Some(name) = engine.path.split(['/', '\\']).filter(|p| !p.is_empty()).find_map(known_stage_name) {
        return name.to_owned();
    }
    if let Some(name) = known_stage_name(&engine.id) {
        return name.to_owned();
    }
    engine.label.clone()
}

/// The name a family reads on cards (`"Sony — ..."` or `"Upmixer"`).
pub fn family_label(family: &str) -> String {
    t(if family == "upmixer" { "profile.spatial_upmixer" } else { "profile.spatial_sony" })
}

/// A stage control's label: the app's own translation for known keys, the
/// stage manifest's label otherwise.
pub fn control_label(key: &str, label: &str) -> String {
    match key {
        "center_focus" => t("spatial.control_center_focus"),
        "ambience_spread" => t("spatial.control_ambience_spread"),
        "correction" => t("spatial.control_correction"),
        _ => label.to_owned(),
    }
}

/// A stage choice's label: the app's own translation for known values, the raw
/// value otherwise.
pub fn choice_label(value: &str) -> String {
    match value {
        "none" => t("spatial.correction_none"),
        "sony-xm6-ba" => t("spatial.correction_sony_xm6_ba"),
        "autoeq" | "autoeq-wh1000xm6" => t("spatial.correction_autoeq"),
        _ => value.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::new_profile;

    fn eng(id: &str, label: &str, path: &str, family: &str) -> SpatialEngine {
        SpatialEngine { id: id.into(), label: label.into(), path: path.into(), family: family.into() }
    }

    fn sample_engines() -> Vec<SpatialEngine> {
        vec![
            eng("sony_native", "Sony native (reference)", r"C:\engines\sony-native-reference\sony.exe", "sony"),
            eng("hpp", "Personalized HPP + XM6 BA", r"C:\engines\personal-hpp-ba\hpp.exe", ""),
            eng("upmixer", "Upmixer + personal ear file", r"C:\engines\experimental-stft\upmixer.exe", "upmixer"),
        ]
    }

    #[test]
    fn normalizes_folder_paths_like_core() {
        assert_eq!(normalize_folder(""), "");
        assert_eq!(normalize_folder("   "), "");
        assert_eq!(normalize_folder(r#""C:\\Engines\\sony""#), r"C:\Engines\sony");
        assert_eq!(normalize_folder(r"  C:\\\\a\\\b  "), r"C:\a\b");
        assert_eq!(normalize_folder(r"\\server\share\\engines"), r"\\server\share\engines");

        let mut p = new_profile();
        p.spatial_engine_registry = r#" "D:\\Spatial\\stages" "#.into();
        assert_eq!(registry_folder(&p), r"D:\Spatial\stages");
    }

    #[test]
    fn classifies_families_and_picks_stage() {
        let list = sample_engines();
        assert!(in_family(&list[0], SpatialMode::Sony));
        assert!(in_family(&list[1], SpatialMode::Sony));
        assert!(!in_family(&list[2], SpatialMode::Sony));
        assert!(in_family(&list[2], SpatialMode::Upmixer));
        assert!(!in_family(&list[0], SpatialMode::Off));

        let mut p = new_profile();
        assert_eq!(current_mode(&p, &list), SpatialMode::Off);
        assert_eq!(stages_in_mode(&list, SpatialMode::Off).len(), 0);

        p.spatial_engine = true;
        p.spatial_engine_path = list[1].path.clone();
        assert_eq!(current_mode(&p, &list), SpatialMode::Sony);
        assert_eq!(stage_for(&list, &p, SpatialMode::Sony).map(|e| &e.id), Some(&list[1].id));
        assert_eq!(stage_for(&list, &p, SpatialMode::Upmixer).map(|e| &e.id), Some(&list[2].id));
        assert_eq!(stage_for(&list, &p, SpatialMode::Off), None);
        assert_eq!(stages_in_mode(&list, SpatialMode::Sony).len(), 2);

        p.spatial_engine_path = list[2].path.clone();
        assert_eq!(current_mode(&p, &list), SpatialMode::Upmixer);
        assert_eq!(stages_in_mode(&list, SpatialMode::Upmixer).len(), 1);
        // Switching back to Sony when path holds Upmixer picks the first Sony stage
        assert_eq!(stage_for(&list, &p, SpatialMode::Sony).map(|e| &e.id), Some(&list[0].id));
    }

    #[test]
    fn labels_stages_families_controls_and_choices() {
        assert_eq!(
            stage_label(&eng("a", "Manifest A", r"C:\stages\sony-native-reference\run.exe", "sony")),
            "Sony — المرجع القياسي"
        );
        assert_eq!(stage_label(&eng("b", "Manifest B", "/opt/stages/personal-hpp-ba/run", "sony")), "Sony XM6 BA");
        assert_eq!(
            stage_label(&eng("c", "Manifest C", r"C:\stages\personal-hpp-no-ba\run.exe", "sony")),
            "Sony HPP (بدون تصحيح)"
        );
        assert_eq!(stage_label(&eng("d", "Manifest D", r"C:\stages\personal-hps\run.exe", "sony")), "Sony HPS");
        assert_eq!(stage_label(&eng("e", "Manifest E", r"C:\stages\experimental-stft\run.exe", "upmixer")), "Upmixer");
        assert_eq!(
            stage_label(&eng("custom", "My Custom Engine", r"C:\stages\custom\run.exe", "sony")),
            "My Custom Engine"
        );

        assert_eq!(family_label("sony"), t("profile.spatial_sony"));
        assert_eq!(family_label("upmixer"), t("profile.spatial_upmixer"));

        assert_eq!(control_label("center_focus", "Center"), t("spatial.control_center_focus"));
        assert_eq!(control_label("ambience_spread", "Ambience"), t("spatial.control_ambience_spread"));
        assert_eq!(control_label("correction", "Correction"), t("spatial.control_correction"));
        assert_eq!(control_label("unknown_key", "Custom Label"), "Custom Label");

        assert_eq!(choice_label("none"), t("spatial.correction_none"));
        assert_eq!(choice_label("sony-xm6-ba"), t("spatial.correction_sony_xm6_ba"));
        assert_eq!(choice_label("autoeq"), t("spatial.correction_autoeq"));
        assert_eq!(choice_label("autoeq-wh1000xm6"), t("spatial.correction_autoeq"));
        assert_eq!(choice_label("other"), "other");
    }
}
