//! Pure-Rust Arabic contextual shaping and visual left-to-right Bidi ordering.
//!
//! `gpui-pre-windows` lays out every shaped glyph run strictly left-to-right in
//! `DrawGlyphRun` and rasterizes individual glyphs at `bidiLevel = 0`, ignoring
//! DirectWrite's `bidiLevel` and `baselineOriginX`. Logical Arabic strings
//! therefore render backwards and disconnected, and parentheses around RTL runs
//! mirror. Shaping Arabic into Unicode Presentation Forms-B (`U+FE80..U+FEFC`),
//! reordering RTL runs into visual left-to-right order, and wrapping lines with
//! Arabic in LRO/PDF (`\u{202D}`..`\u{202C}`) keeps DirectWrite at an even
//! `bidiLevel` with zero extra glyph width and zero `.notdef` tofu glyphs.

const LRO: char = '\u{202D}';
const PDF: char = '\u{202C}';

/// Returns `true` when `s` contains any character in the Unicode Arabic blocks
/// (`U+0600..=U+06FF`, `U+0750..=U+077F`, `U+08A0..=U+08FF`).
pub fn has_arabic(s: &str) -> bool {
    s.chars().any(is_arabic_block)
}

fn is_arabic_block(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{06FF}' | '\u{0750}'..='\u{077F}' | '\u{08A0}'..='\u{08FF}')
}

/// Returns `true` for Arabic combining marks (harakat, tatweel-transparent
/// vowel marks, maddah, hamza marks, and Quranic marks) that join transparently.
fn is_arabic_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0610}'..='\u{061A}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06DC}'
            | '\u{06DF}'..='\u{06E4}'
            | '\u{06E7}'..='\u{06E8}'
            | '\u{06EA}'..='\u{06ED}'
    )
}

/// Contextual glyphs `(isolated, final, initial, medial)` in Arabic Presentation
/// Forms-B (`U+FE80..=U+FEFC`), plus tatweel (`U+0640`).
#[derive(Clone, Copy)]
struct ArabicForms {
    isolated: char,
    final_form: Option<char>,
    initial: Option<char>,
    medial: Option<char>,
}

const fn forms(isolated: char, final_form: Option<char>, initial: Option<char>, medial: Option<char>) -> ArabicForms {
    ArabicForms { isolated, final_form, initial, medial }
}

fn arabic_forms(c: char) -> Option<ArabicForms> {
    Some(match c {
        '\u{0621}' => forms('\u{FE80}', None, None, None),
        '\u{0622}' => forms('\u{FE81}', Some('\u{FE82}'), None, None),
        '\u{0623}' => forms('\u{FE83}', Some('\u{FE84}'), None, None),
        '\u{0624}' => forms('\u{FE85}', Some('\u{FE86}'), None, None),
        '\u{0625}' => forms('\u{FE87}', Some('\u{FE88}'), None, None),
        '\u{0626}' => forms('\u{FE89}', Some('\u{FE8A}'), Some('\u{FE8B}'), Some('\u{FE8C}')),
        '\u{0627}' => forms('\u{FE8D}', Some('\u{FE8E}'), None, None),
        '\u{0628}' => forms('\u{FE8F}', Some('\u{FE90}'), Some('\u{FE91}'), Some('\u{FE92}')),
        '\u{0629}' => forms('\u{FE93}', Some('\u{FE94}'), None, None),
        '\u{062A}' => forms('\u{FE95}', Some('\u{FE96}'), Some('\u{FE97}'), Some('\u{FE98}')),
        '\u{062B}' => forms('\u{FE99}', Some('\u{FE9A}'), Some('\u{FE9B}'), Some('\u{FE9C}')),
        '\u{062C}' => forms('\u{FE9D}', Some('\u{FE9E}'), Some('\u{FE9F}'), Some('\u{FEA0}')),
        '\u{062D}' => forms('\u{FEA1}', Some('\u{FEA2}'), Some('\u{FEA3}'), Some('\u{FEA4}')),
        '\u{062E}' => forms('\u{FEA5}', Some('\u{FEA6}'), Some('\u{FEA7}'), Some('\u{FEA8}')),
        '\u{062F}' => forms('\u{FEA9}', Some('\u{FEAA}'), None, None),
        '\u{0630}' => forms('\u{FEAB}', Some('\u{FEAC}'), None, None),
        '\u{0631}' => forms('\u{FEAD}', Some('\u{FEAE}'), None, None),
        '\u{0632}' => forms('\u{FEAF}', Some('\u{FEB0}'), None, None),
        '\u{0633}' => forms('\u{FEB1}', Some('\u{FEB2}'), Some('\u{FEB3}'), Some('\u{FEB4}')),
        '\u{0634}' => forms('\u{FEB5}', Some('\u{FEB6}'), Some('\u{FEB7}'), Some('\u{FEB8}')),
        '\u{0635}' => forms('\u{FEB9}', Some('\u{FEBA}'), Some('\u{FEBB}'), Some('\u{FEBC}')),
        '\u{0636}' => forms('\u{FEBD}', Some('\u{FEBE}'), Some('\u{FEBF}'), Some('\u{FEC0}')),
        '\u{0637}' => forms('\u{FEC1}', Some('\u{FEC2}'), Some('\u{FEC3}'), Some('\u{FEC4}')),
        '\u{0638}' => forms('\u{FEC5}', Some('\u{FEC6}'), Some('\u{FEC7}'), Some('\u{FEC8}')),
        '\u{0639}' => forms('\u{FEC9}', Some('\u{FECA}'), Some('\u{FECB}'), Some('\u{FECC}')),
        '\u{063A}' => forms('\u{FECD}', Some('\u{FECE}'), Some('\u{FECF}'), Some('\u{FED0}')),
        // Tatweel causes joining on both sides and keeps its U+0640 codepoint.
        '\u{0640}' => forms('\u{0640}', Some('\u{0640}'), Some('\u{0640}'), Some('\u{0640}')),
        '\u{0641}' => forms('\u{FED1}', Some('\u{FED2}'), Some('\u{FED3}'), Some('\u{FED4}')),
        '\u{0642}' => forms('\u{FED5}', Some('\u{FED6}'), Some('\u{FED7}'), Some('\u{FED8}')),
        '\u{0643}' => forms('\u{FED9}', Some('\u{FEDA}'), Some('\u{FEDB}'), Some('\u{FEDC}')),
        '\u{0644}' => forms('\u{FEDD}', Some('\u{FEDE}'), Some('\u{FEDF}'), Some('\u{FEE0}')),
        '\u{0645}' => forms('\u{FEE1}', Some('\u{FEE2}'), Some('\u{FEE3}'), Some('\u{FEE4}')),
        '\u{0646}' => forms('\u{FEE5}', Some('\u{FEE6}'), Some('\u{FEE7}'), Some('\u{FEE8}')),
        '\u{0647}' => forms('\u{FEE9}', Some('\u{FEEA}'), Some('\u{FEEB}'), Some('\u{FEEC}')),
        '\u{0648}' => forms('\u{FEED}', Some('\u{FEEE}'), None, None),
        '\u{0649}' => forms('\u{FEEF}', Some('\u{FEF0}'), None, None),
        '\u{064A}' => forms('\u{FEF1}', Some('\u{FEF2}'), Some('\u{FEF3}'), Some('\u{FEF4}')),
        _ => return None,
    })
}

fn lam_alef_forms(second: char) -> Option<ArabicForms> {
    Some(match second {
        '\u{0622}' => forms('\u{FEF5}', Some('\u{FEF6}'), None, None),
        '\u{0623}' => forms('\u{FEF7}', Some('\u{FEF8}'), None, None),
        '\u{0625}' => forms('\u{FEF9}', Some('\u{FEFA}'), None, None),
        '\u{0627}' => forms('\u{FEFB}', Some('\u{FEFC}'), None, None),
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BidiClass {
    L,
    R,
    Al,
    En,
    An,
    Es,
    Et,
    Cs,
    Nsm,
    Ws,
    On,
}

fn classify_char(c: char) -> BidiClass {
    match c {
        '0'..='9' | '\u{06F0}'..='\u{06F9}' => BidiClass::En,
        '\u{0660}'..='\u{0669}' | '\u{066B}'..='\u{066C}' => BidiClass::An,
        '+' | '-' => BidiClass::Es,
        '#' | '$' | '%' | '\u{00B0}' | '\u{0609}' | '\u{060A}' | '\u{066A}' => BidiClass::Et,
        ',' | '.' | ':' | '/' | '\u{00A0}' | '\u{060C}' => BidiClass::Cs,
        ' ' | '\t' => BidiClass::Ws,
        c if is_arabic_mark(c) => BidiClass::Nsm,
        '\u{0608}'
        | '\u{060B}'
        | '\u{060D}'
        | '\u{061B}'..='\u{064A}'
        | '\u{066D}'..='\u{066F}'
        | '\u{0671}'..='\u{06D5}'
        | '\u{06FA}'..='\u{06FF}'
        | '\u{0750}'..='\u{077F}'
        | '\u{08A0}'..='\u{08FF}'
        | '\u{FB50}'..='\u{FDFF}'
        | '\u{FE70}'..='\u{FEFC}' => BidiClass::Al,
        '\u{0590}'..='\u{05FF}' | '\u{200F}' => BidiClass::R,
        '!'..='/' | ';'..='@' | '['..='`' | '{'..='~' | '\u{2000}'..='\u{27BF}' | '\u{00A1}'..='\u{00BF}' => {
            BidiClass::On
        }
        _ => BidiClass::L,
    }
}

fn mirror_bracket(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        _ => return None,
    })
}

fn bracket_pair_match(open: char, close: char) -> bool {
    matches!((open, close), ('(', ')') | ('[', ']') | ('{', '}') | ('<', '>'))
}

fn is_open_bracket(c: char) -> bool {
    matches!(c, '(' | '[' | '{' | '<')
}

fn is_close_bracket(c: char) -> bool {
    matches!(c, ')' | ']' | '}' | '>')
}

struct RawCluster {
    base: char,
    marks: Vec<char>,
}

struct ShapedCluster {
    text: String,
    orig_base: char,
    class: BidiClass,
}

fn shape_clusters(line: &str) -> Vec<ShapedCluster> {
    let mut raw: Vec<RawCluster> = Vec::new();
    for c in line.chars() {
        if is_arabic_mark(c)
            && let Some(prev) = raw.last_mut()
        {
            prev.marks.push(c);
            continue;
        }
        raw.push(RawCluster { base: c, marks: Vec::new() });
    }

    struct Pending {
        orig_base: char,
        marks: Vec<char>,
        forms: Option<ArabicForms>,
    }

    let mut pending: Vec<Pending> = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i].base == '\u{0644}'
            && i + 1 < raw.len()
            && let Some(lig) = lam_alef_forms(raw[i + 1].base)
        {
            let mut marks = raw[i].marks.clone();
            marks.extend_from_slice(&raw[i + 1].marks);
            pending.push(Pending { orig_base: '\u{0644}', marks, forms: Some(lig) });
            i += 2;
            continue;
        }
        let forms = arabic_forms(raw[i].base);
        pending.push(Pending { orig_base: raw[i].base, marks: raw[i].marks.clone(), forms });
        i += 1;
    }

    let mut out = Vec::with_capacity(pending.len());
    for idx in 0..pending.len() {
        let p = &pending[idx];
        let mut text = String::new();
        if let Some(f) = p.forms {
            let prev_joins = idx > 0 && pending[idx - 1].forms.is_some_and(|pf| pf.initial.is_some());
            let next_joins =
                idx + 1 < pending.len() && pending[idx + 1].forms.is_some_and(|nf| nf.final_form.is_some());
            let shaped = match (prev_joins, next_joins) {
                (true, true) => f.medial.or(f.final_form).unwrap_or(f.isolated),
                (true, false) => f.final_form.unwrap_or(f.isolated),
                (false, true) => f.initial.unwrap_or(f.isolated),
                (false, false) => f.isolated,
            };
            text.push(shaped);
        } else {
            text.push(p.orig_base);
        }
        for &m in &p.marks {
            text.push(m);
        }
        out.push(ShapedCluster { text, orig_base: p.orig_base, class: classify_char(p.orig_base) });
    }
    out
}

/// Applies UAX #9 weak/neutral/bracket resolution at LTR base level 0 and
/// reorders runs into visual left-to-right order.
fn shape_line_for_ltr(line: &str) -> String {
    if !has_arabic(line) {
        return line.to_owned();
    }

    let mut clusters = shape_clusters(line);
    let len = clusters.len();
    if len == 0 {
        return String::new();
    }

    let mut types: Vec<BidiClass> = clusters.iter().map(|c| c.class).collect();
    let orig_ws: Vec<bool> = types.iter().map(|&t| t == BidiClass::Ws).collect();

    // W1: NSM takes previous type (sos = L).
    let mut prev_type = BidiClass::L;
    for t in &mut types {
        if *t == BidiClass::Nsm {
            *t = prev_type;
        }
        prev_type = *t;
    }

    // W2: EN preceded by strong AL becomes AN.
    let mut last_strong = BidiClass::L;
    for t in &mut types {
        match *t {
            BidiClass::L | BidiClass::R | BidiClass::Al => last_strong = *t,
            BidiClass::En if last_strong == BidiClass::Al => *t = BidiClass::An,
            _ => {}
        }
    }

    // W3: AL -> R.
    for t in &mut types {
        if *t == BidiClass::Al {
            *t = BidiClass::R;
        }
    }

    // W4: Single ES between EN, or single CS between same number class.
    for i in 1..len.saturating_sub(1) {
        match types[i] {
            BidiClass::Es if types[i - 1] == BidiClass::En && types[i + 1] == BidiClass::En => {
                types[i] = BidiClass::En;
            }
            BidiClass::Cs if types[i - 1] == BidiClass::En && types[i + 1] == BidiClass::En => {
                types[i] = BidiClass::En;
            }
            BidiClass::Cs if types[i - 1] == BidiClass::An && types[i + 1] == BidiClass::An => {
                types[i] = BidiClass::An;
            }
            _ => {}
        }
    }

    // W5: Sequence of ET adjacent to EN becomes EN.
    let mut i = 0;
    while i < len {
        if types[i] == BidiClass::Et {
            let start = i;
            while i < len && types[i] == BidiClass::Et {
                i += 1;
            }
            let left_en = start > 0 && types[start - 1] == BidiClass::En;
            let right_en = i < len && types[i] == BidiClass::En;
            if left_en || right_en {
                for t in &mut types[start..i] {
                    *t = BidiClass::En;
                }
            }
        } else {
            i += 1;
        }
    }

    // W6: Remaining ES, ET, CS -> ON.
    for t in &mut types {
        if matches!(*t, BidiClass::Es | BidiClass::Et | BidiClass::Cs) {
            *t = BidiClass::On;
        }
    }

    // W7: EN preceded by strong L (including sos = L) -> L.
    let mut last_lr = BidiClass::L;
    for t in &mut types {
        match *t {
            BidiClass::L | BidiClass::R => last_lr = *t,
            BidiClass::En if last_lr == BidiClass::L => *t = BidiClass::L,
            _ => {}
        }
    }

    // N0: Matched bracket pairs (UAX #9 BD16/N0) at embedding direction L.
    let mut stack: Vec<(usize, char)> = Vec::new();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (idx, c) in clusters.iter().enumerate() {
        if types[idx] != BidiClass::On {
            continue;
        }
        if is_open_bracket(c.orig_base) {
            if stack.len() < 63 {
                stack.push((idx, c.orig_base));
            }
        } else if is_close_bracket(c.orig_base)
            && let Some(pos) = stack.iter().rposition(|&(_, open)| bracket_pair_match(open, c.orig_base))
        {
            let (open_idx, _) = stack[pos];
            stack.truncate(pos);
            pairs.push((open_idx, idx));
        }
    }
    pairs.sort_by_key(|&(open, _)| open);

    for (open, close) in pairs {
        let mut has_l = false;
        let mut has_r = false;
        for &t in &types[(open + 1)..close] {
            match t {
                BidiClass::L => has_l = true,
                BidiClass::R | BidiClass::En | BidiClass::An => has_r = true,
                _ => {}
            }
        }
        if has_l {
            types[open] = BidiClass::L;
            types[close] = BidiClass::L;
        } else if has_r {
            let mut prev_strong = BidiClass::L;
            for &t in types[..open].iter().rev() {
                match t {
                    BidiClass::L => {
                        prev_strong = BidiClass::L;
                        break;
                    }
                    BidiClass::R | BidiClass::En | BidiClass::An => {
                        prev_strong = BidiClass::R;
                        break;
                    }
                    _ => {}
                }
            }
            types[open] = prev_strong;
            types[close] = prev_strong;
        }
    }

    // N1 & N2: Neutrals between same strong dir take it; else embedding dir L.
    let strong_for_ni = |t: BidiClass| -> Option<BidiClass> {
        match t {
            BidiClass::L => Some(BidiClass::L),
            BidiClass::R | BidiClass::En | BidiClass::An => Some(BidiClass::R),
            _ => None,
        }
    };
    let mut idx = 0;
    while idx < len {
        if strong_for_ni(types[idx]).is_none() {
            let start = idx;
            while idx < len && strong_for_ni(types[idx]).is_none() {
                idx += 1;
            }
            let left = if start > 0 { strong_for_ni(types[start - 1]).unwrap_or(BidiClass::L) } else { BidiClass::L };
            let right = if idx < len { strong_for_ni(types[idx]).unwrap_or(BidiClass::L) } else { BidiClass::L };
            let resolved = if left == right { left } else { BidiClass::L };
            for t in &mut types[start..idx] {
                *t = resolved;
            }
        } else {
            idx += 1;
        }
    }

    // I1: Base embedding level is 0 (LTR).
    let mut levels: Vec<u8> = types
        .iter()
        .map(|t| match t {
            BidiClass::L => 0,
            BidiClass::R => 1,
            BidiClass::En | BidiClass::An => 2,
            _ => 0,
        })
        .collect();

    // L1: Trailing whitespace on a line resets to paragraph embedding level 0.
    for i in (0..len).rev() {
        if orig_ws[i] {
            levels[i] = 0;
        } else {
            break;
        }
    }

    // L4: Mirror brackets on odd (RTL) levels before visual reversal.
    for (idx, level) in levels.iter().enumerate() {
        if level % 2 == 1
            && clusters[idx].text.chars().count() == 1
            && let Some(mirrored) = mirror_bracket(clusters[idx].orig_base)
        {
            clusters[idx].text.clear();
            clusters[idx].text.push(mirrored);
        }
    }

    // L2: Reverse contiguous runs from highest level down to level 1.
    let max_level = levels.iter().copied().max().unwrap_or(0);
    let mut order: Vec<usize> = (0..len).collect();
    for lvl in (1..=max_level).rev() {
        let mut pos = 0;
        while pos < len {
            if levels[order[pos]] >= lvl {
                let start = pos;
                while pos < len && levels[order[pos]] >= lvl {
                    pos += 1;
                }
                order[start..pos].reverse();
            } else {
                pos += 1;
            }
        }
    }

    let mut out = String::with_capacity(line.len() + 8);
    out.push(LRO);
    for idx in order {
        out.push_str(&clusters[idx].text);
    }
    out.push(PDF);
    out
}

/// Shapes Arabic text into visual left-to-right Presentation Forms-B wrapped in
/// LRO/PDF so `gpui-pre-windows`'s LTR `DrawGlyphRun` renders Arabic connected
/// and properly ordered without mirroring ASCII brackets.
///
/// Strings without Arabic characters are returned unchanged without extra
/// formatting controls. Newlines (`\n` / `\r\n`) are preserved per line.
pub fn shape_for_ltr(input: &str) -> String {
    if !has_arabic(input) {
        return input.to_owned();
    }

    let mut out = String::with_capacity(input.len() + 16);
    for (idx, raw_line) in input.split('\n').enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        if let Some(stripped) = raw_line.strip_suffix('\r') {
            out.push_str(&shape_line_for_ltr(stripped));
            out.push('\r');
        } else {
            out.push_str(&shape_line_for_ltr(raw_line));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip_lro(s: &str) -> &str {
        s.strip_prefix(LRO).and_then(|rest| rest.strip_suffix(PDF)).unwrap_or(s)
    }

    #[test]
    fn fast_path_for_non_arabic() {
        assert!(!has_arabic(""));
        assert!(!has_arabic("Sony XM6 BA (v3.1.3)"));
        assert!(!has_arabic("日本語 • 한국어 • Français"));
        assert_eq!(shape_for_ltr("Sony XM6 BA"), "Sony XM6 BA");
        assert!(!shape_for_ltr("Hello\nWorld").contains(LRO));
    }

    #[test]
    fn detects_all_arabic_unicode_blocks() {
        assert!(has_arabic("المرحلة"));
        assert!(has_arabic("Sony — المرجع القياسي"));
        assert!(has_arabic("\u{0750}"));
        assert!(has_arabic("\u{08A0}"));
        // Already shaped Presentation Forms-B keeps shape_for_ltr idempotent.
        let shaped = shape_for_ltr("المرحلة");
        assert!(!has_arabic(&shaped));
        assert_eq!(shape_for_ltr(&shaped), shaped);
    }

    #[test]
    fn shapes_single_word_almarhala_visually_ltr() {
        // ا ل م ر ح ل ة -> visual LTR: ة (fin) ل (med) ح (ini) ر (fin) م (med) ل (ini) ا (iso)
        let shaped = shape_for_ltr("المرحلة");
        assert!(shaped.starts_with(LRO) && shaped.ends_with(PDF));
        assert_eq!(strip_lro(&shaped), "\u{FE94}\u{FEE0}\u{FEA3}\u{FEAE}\u{FEE4}\u{FEDF}\u{FE8D}");
    }

    #[test]
    fn shapes_app_arabic_phrases_and_mixed_latin_brackets() {
        let off = shape_for_ltr("إيقاف التأثير");
        // First word (rightmost): إ ي ق ا ف -> إ(FE87) ي(FEF3) ق(FED8) ا(FE8E) ف(FED1)
        // Second word (leftmost): ا ل ت أ ث ي ر -> ر(FEAE) ي(FEF4) ث(FE9B) أ(FE84) ت(FE98) ل(FEDF) ا(FE8D)
        assert_eq!(
            strip_lro(&off),
            "\u{FEAE}\u{FEF4}\u{FE9B}\u{FE84}\u{FE98}\u{FEDF}\u{FE8D} \u{FED1}\u{FE8E}\u{FED8}\u{FEF3}\u{FE87}"
        );

        // Mixed Latin + em-dash + Arabic
        let sony = shape_for_ltr("Sony — المرجع القياسي");
        let inner = strip_lro(&sony);
        assert!(inner.starts_with("Sony — "));
        assert_eq!(
            &inner["Sony — ".len()..],
            "\u{FEF2}\u{FEB3}\u{FE8E}\u{FEF4}\u{FED8}\u{FEDF}\u{FE8D} \u{FECA}\u{FE9F}\u{FEAE}\u{FEE4}\u{FEDF}\u{FE8D}"
        );

        // Mixed Latin + parentheses enclosing Arabic: parentheses stay un-mirrored!
        let hpp = shape_for_ltr("Sony HPP (بدون تصحيح)");
        let inner_hpp = strip_lro(&hpp);
        assert!(inner_hpp.starts_with("Sony HPP ("));
        assert!(inner_hpp.ends_with(')'));
        assert_eq!(inner_hpp, "Sony HPP (\u{FEA2}\u{FEF4}\u{FEA4}\u{FEBC}\u{FE97} \u{FEE5}\u{FEED}\u{FEAA}\u{FE91})");

        // Remaining UI strings render without unshaped U+0621..U+064A letters
        for raw in ["تركيز الوسط", "انتشار الأجواء", "تصحيح السماعة", "بدون تصحيح"]
        {
            let shaped = shape_for_ltr(raw);
            assert!(shaped.starts_with(LRO) && shaped.ends_with(PDF));
            assert!(!has_arabic(&shaped), "unshaped Arabic remained in {shaped:?}");
        }
    }

    #[test]
    fn shapes_tatweel_and_harakat_transparently() {
        // Tatweel U+0640 joins on both sides
        let tat = shape_for_ltr("بـت");
        assert_eq!(strip_lro(&tat), "\u{FE96}\u{0640}\u{FE91}");

        // Combining harakat stay attached after their shaped base letter in visual LTR order
        let marks = shape_for_ltr("بِسْمِ");
        assert_eq!(strip_lro(&marks), "\u{FEE2}\u{0650}\u{FEB4}\u{0652}\u{FE91}\u{0650}");

        // Alef Maksura + Hamza + Teh Marbuta + Waw
        let extra = shape_for_ltr("ءىةو");
        assert_eq!(strip_lro(&extra), "\u{FEED}\u{FE93}\u{FEEF}\u{FE80}");
    }

    #[test]
    fn shapes_mandatory_lam_alef_ligatures_including_with_harakat() {
        // Isolated لا, لأ, لإ, لآ
        assert_eq!(strip_lro(&shape_for_ltr("لا")), "\u{FEFB}");
        assert_eq!(strip_lro(&shape_for_ltr("لأ")), "\u{FEF7}");
        assert_eq!(strip_lro(&shape_for_ltr("لإ")), "\u{FEF9}");
        assert_eq!(strip_lro(&shape_for_ltr("لآ")), "\u{FEF5}");

        // Final (joined to preceding dual-joining letter بـ)
        assert_eq!(strip_lro(&shape_for_ltr("بلا")), "\u{FEFC}\u{FE91}");
        assert_eq!(strip_lro(&shape_for_ltr("بلأ")), "\u{FEF8}\u{FE91}");
        assert_eq!(strip_lro(&shape_for_ltr("بلإ")), "\u{FEFA}\u{FE91}");
        assert_eq!(strip_lro(&shape_for_ltr("بلآ")), "\u{FEF6}\u{FE91}");

        // Combining mark between Lam and Alef still forms ligature and keeps mark attached
        assert_eq!(strip_lro(&shape_for_ltr("لَا")), "\u{FEFB}\u{064E}");
        assert_eq!(strip_lro(&shape_for_ltr("بِلَا")), "\u{FEFC}\u{064E}\u{FE91}\u{0650}");
    }

    #[test]
    fn keeps_embedded_digits_and_versions_ltr_inside_arabic() {
        let nums = shape_for_ltr("مرحبا 123 عالم");
        assert_eq!(strip_lro(&nums), "\u{FEE2}\u{FEDF}\u{FE8E}\u{FECB} 123 \u{FE8E}\u{FE92}\u{FEA3}\u{FEAE}\u{FEE3}");

        let ver = shape_for_ltr("نسخة 3.1.3 هنا");
        assert_eq!(strip_lro(&ver), "\u{FE8E}\u{FEE8}\u{FEEB} 3.1.3 \u{FE94}\u{FEA8}\u{FEB4}\u{FEE7}");
    }

    #[test]
    fn handles_brackets_inside_arabic_vs_surrounding_arabic() {
        // Standalone "(بدون)" -> outer parens stay LTR ( ... )
        assert_eq!(strip_lro(&shape_for_ltr("(بدون)")), "(\u{FEE5}\u{FEED}\u{FEAA}\u{FE91})");

        // Brackets enclosed within Arabic sentence -> mirrored & reordered inside RTL run
        let nested = shape_for_ltr("ب (ت)");
        assert_eq!(strip_lro(&nested), "(\u{FE95}) \u{FE8F}");
    }

    #[test]
    fn preserves_newlines_and_leaves_pure_ltr_lines_unwrapped() {
        let multi = shape_for_ltr("English line\nالمرحلة\r\nDone");
        assert_eq!(
            multi,
            format!("English line\n{LRO}\u{FE94}\u{FEE0}\u{FEA3}\u{FEAE}\u{FEE4}\u{FEDF}\u{FE8D}{PDF}\r\nDone")
        );
    }
}
