use super::terminal_theme::{self, ANSI, MAX_BYTES};
use serde_json::{json, Value};
use std::collections::BTreeMap;

const ANSI_COUNT: usize = 16;
const PALETTE_COUNT: usize = 256;
const EXTENDED_COUNT: usize = PALETTE_COUNT - ANSI_COUNT;
const NAME_MAX: usize = 80;
const SIMPLE: [(&str, &str); 6] = [
    ("foreground", "foreground"),
    ("background", "background"),
    ("cursor-color", "cursor"),
    ("cursor-text", "cursorAccent"),
    ("selection-foreground", "selectionForeground"),
    ("selection-background", "selectionBackground"),
];
pub type Imported = (Value, Vec<String>);
pub fn parse(input: &str, filename: &str) -> Result<Imported, String> {
    if input.len() > MAX_BYTES {
        return Err("theme exceeds the 64 KiB import limit".into());
    }
    match terminal_theme::normalize(input.as_bytes()) {
        Ok(value) => {
            let warnings = contrast_warnings(&value);
            return Ok((value, warnings));
        }
        Err(error)
            if input.trim_start().starts_with('{')
                || !input.lines().any(|line| {
                    let line = line.trim();
                    if line.starts_with('#') {
                        return false;
                    }
                    line.split_once('=').is_some_and(|(key, _)| {
                        key.trim().eq_ignore_ascii_case("palette")
                            || SIMPLE
                                .iter()
                                .any(|(name, _)| key.trim().eq_ignore_ascii_case(name))
                    })
                }) =>
        {
            return Err(error)
        }
        Err(_) => {}
    }
    let mut value = terminal_theme::builtin().clone();
    let name = filename
        .rsplit_once('.')
        .map_or(filename, |(stem, _)| stem)
        .trim();
    value["name"] = json!(if name.is_empty() {
        "Imported Ghostty".into()
    } else {
        name.chars().take(NAME_MAX).collect::<String>()
    });
    value.as_object_mut().unwrap().remove("author");
    value.as_object_mut().unwrap().remove("license");
    let mut warnings = Vec::new();
    let mut seen = BTreeMap::new();
    let mut supplied = std::collections::BTreeSet::new();
    let mut palette = BTreeMap::new();
    for (offset, line) in input.lines().enumerate() {
        let line = line.trim();
        let number = offset + 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, raw)) = line.split_once('=') else {
            warnings.push(format!("Line {number}: ignored malformed Ghostty setting"));
            continue;
        };
        let key = key.trim().to_ascii_lowercase();
        let raw = raw.trim();
        let (identity, color) =
            if let Some((_, mapped)) = SIMPLE.iter().find(|(name, _)| *name == key) {
                let normalized = normalize_color(raw, *mapped == "selectionBackground", number)?;
                value["colors"][*mapped] = json!(normalized);
                supplied.insert((*mapped).to_string());
                (key.clone(), None)
            } else if key == "palette" {
                let Some((index, raw)) = raw.split_once('=') else {
                    return Err(format!("Line {number}: palette must be INDEX=#RRGGBB"));
                };
                let index = index.trim();
                let parsed = index.parse::<usize>().ok().filter(|value| {
                    *value < PALETTE_COUNT
                        && index.len() <= 3
                        && index.bytes().all(|b| b.is_ascii_digit())
                });
                let Some(index) = parsed else {
                    return Err(format!(
                        "Line {number}: invalid Ghostty palette index {index:?}"
                    ));
                };
                (
                    format!("palette:{index}"),
                    Some((index, normalize_color(raw.trim(), false, number)?)),
                )
            } else {
                warnings.push(format!("Line {number}: ignored Ghostty key {key:?}"));
                continue;
            };
        if let Some(previous) = seen.insert(identity.clone(), number) {
            warnings.push(format!(
                "Line {number}: duplicate {identity} replaces line {previous}"
            ));
        }
        if let Some((index, color)) = color {
            palette.insert(index, color);
        }
    }
    for (index, key) in ANSI.iter().enumerate() {
        if let Some(color) = palette.get(&index) {
            value["colors"][*key] = json!(color);
            supplied.insert((*key).to_string());
        }
    }
    let missing: Vec<_> = SIMPLE
        .iter()
        .map(|(_, key)| *key)
        .chain(ANSI)
        .filter(|key| !supplied.contains(*key))
        .collect();
    if !missing.is_empty() {
        warnings.push(format!(
            "Filled missing colors from Puppet Master: {}",
            missing.join(", ")
        ));
    }
    let extended = palette.keys().filter(|index| **index >= ANSI_COUNT).count();
    if extended == EXTENDED_COUNT {
        value["colors"]["extendedAnsi"] = json!((ANSI_COUNT..PALETTE_COUNT)
            .map(|index| &palette[&index])
            .collect::<Vec<_>>());
    } else if extended > 0 {
        warnings.push(format!("Ignored partial extended palette ({extended}/240 colors); ANSI 16–255 must be complete"));
    }
    warnings.extend(contrast_warnings(&value));
    Ok((
        terminal_theme::normalize(value.to_string().as_bytes())?,
        warnings,
    ))
}
fn contrast_warnings(value: &Value) -> Vec<String> {
    const MIN_CONTRAST: f64 = 4.5;
    const LUMINANCE_OFFSET: f64 = 0.05;
    let luminance = |key: &str| {
        let raw = value["colors"][key].as_str().unwrap_or("#000000");
        [1, 3, 5]
            .into_iter()
            .zip([0.2126, 0.7152, 0.0722])
            .map(|(start, weight)| {
                let channel = u8::from_str_radix(&raw[start..start + 2], 16).unwrap_or_default()
                    as f64
                    / u8::MAX as f64;
                weight
                    * if channel <= 0.04045 {
                        channel / 12.92
                    } else {
                        ((channel + 0.055) / 1.055).powf(2.4)
                    }
            })
            .sum::<f64>()
    };
    let a = luminance("foreground");
    let b = luminance("background");
    let ratio = (a.max(b) + LUMINANCE_OFFSET) / (a.min(b) + LUMINANCE_OFFSET);
    if ratio < MIN_CONTRAST {
        vec![format!(
            "Foreground/background contrast is {ratio:.2}:1; 4.5:1 is recommended for text."
        )]
    } else {
        Vec::new()
    }
}
fn normalize_color(raw: &str, alpha: bool, line: usize) -> Result<String, String> {
    if !(raw.len() == 7 || alpha && raw.len() == 9)
        || !raw.starts_with('#')
        || !raw.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
    {
        return Err(format!(
            "Line {line}: color must be {}, not {raw:?}",
            if alpha {
                "#RRGGBB or #RRGGBBAA"
            } else {
                "#RRGGBB"
            }
        ));
    }
    Ok(raw.to_ascii_lowercase())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ghostty_colors_are_data_with_duplicates_fallbacks_and_partial_palette_diagnostics() {
        let (theme,warnings)=parse("foreground=#AABBCC\nforeground=#123456\nconfig-file=/missing\ncommand=touch forbidden\npalette=1=#112233\npalette=17=#abcdef", "Example.theme").unwrap();
        assert_eq!(theme["name"], "Example");
        assert_eq!(theme["colors"]["foreground"], "#123456");
        assert_eq!(theme["colors"]["red"], "#112233");
        assert!(theme["colors"].get("extendedAnsi").is_none());
        assert!(warnings.iter().any(|v| v.contains("duplicate foreground")));
        assert!(warnings
            .iter()
            .any(|v| v.contains("ignored Ghostty key \"command\"")));
        assert!(warnings
            .iter()
            .any(|v| v.contains("partial extended palette")));
        assert!(warnings.iter().any(|v| v.contains("Filled missing colors")));
    }
    #[test]
    fn native_and_ghostty_imports_report_low_contrast() {
        let mut value = terminal_theme::builtin().clone();
        value["colors"]["foreground"] = value["colors"]["background"].clone();
        assert!(parse(&value.to_string(), "theme.json")
            .unwrap()
            .1
            .iter()
            .any(|v| v.contains("1.00:1")));
        assert!(parse("foreground=#000000\nbackground=#000000", "theme")
            .unwrap()
            .1
            .iter()
            .any(|v| v.contains("1.00:1")));
    }
    #[test]
    fn malformed_json_and_invalid_colors_do_not_fall_back() {
        assert!(parse("{\"background\":\"#000000\"}", "invalid.json").is_err());
        assert!(parse("background=red", "invalid").is_err());
        assert!(parse("palette=256=#ffffff", "invalid").is_err());
        assert!(parse("command=ignored", "invalid").is_err());
        let input = (0..PALETTE_COUNT)
            .map(|i| format!("palette={i}=#112233"))
            .collect::<Vec<_>>()
            .join("\n");
        let (theme, _) = parse(&input, "Complete").unwrap();
        assert_eq!(
            theme["colors"]["extendedAnsi"].as_array().unwrap().len(),
            EXTENDED_COUNT
        );
    }
}
