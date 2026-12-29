//! Interface language: English, or one of the translations in `assets/i18n`, most of them Kate's own.

use crate::languages::LANGUAGES;
use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;

pub(crate) type Catalog = HashMap<&'static str, &'static str>;

/// Translations for the user's language; empty for English.
fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| load(&preferred_languages()))
}

fn parse(text: &'static str) -> Catalog {
    text.lines().filter_map(|line| line.split_once('\t')).collect()
}

/// Catalog for the first language that Crate has. English needs none, so it ends the search.
pub(crate) fn load(preferred: &[String]) -> Catalog {
    for tag in preferred {
        let code = code_for(tag);
        if code == "en" {
            break;
        }
        if let Some((_, kate, extra)) = LANGUAGES.iter().find(|(c, ..)| *c == code) {
            // Kate's own wording wins over Crate's additions.
            let mut catalog = parse(extra);
            catalog.extend(parse(kate));
            return catalog;
        }
    }
    Catalog::new()
}

/// KDE's code for a language tag such as `pt-BR`, `zh-Hant-HK`, `sr_RS@latin` or `de_DE.UTF-8`.
fn code_for(tag: &str) -> String {
    let tag = tag.to_ascii_lowercase();
    let mut parts = tag.split(['-', '_', '@', '.']);
    let lang = parts.next().unwrap_or_default();
    let rest: Vec<&str> = parts.collect();
    let has = |names: &[&str]| rest.iter().any(|part| names.contains(part));
    if has(&["arab", "hebr"]) {
        return String::new(); // right-to-left script, not supported
    }
    match lang {
        "en" if has(&["gb"]) => "en_GB",
        "pt" if has(&["br"]) => "pt_BR",
        "zh" if has(&["hant", "tw", "hk", "mo"]) && !has(&["hans"]) => "zh_TW",
        "zh" => "zh_CN",
        "ca" if has(&["valencia"]) => "ca@valencia",
        "sr" => match (has(&["ba", "me", "ijekavian", "ijekavianlatin"]), has(&["latn", "latin", "ijekavianlatin"])) {
            (true, true) => "sr@ijekavianlatin",
            (true, false) => "sr@ijekavian",
            (false, true) => "sr@latin",
            (false, false) => "sr",
        },
        "uz" if has(&["cyrl", "cyrillic"]) => "uz@cyrillic",
        "no" => "nb",
        _ => lang,
    }
    .to_owned()
}

/// Language tags in order of preference. The `LANGUAGE` variable overrides the system's.
fn preferred_languages() -> Vec<String> {
    match std::env::var("LANGUAGE") {
        Ok(list) if !list.is_empty() => list.split(':').map(str::to_owned).collect(),
        _ => system_languages(),
    }
}

/// Windows display languages, which can differ from the regional format.
#[cfg(windows)]
fn system_languages() -> Vec<String> {
    use windows_sys::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
    let (mut count, mut len) = (0u32, 0u32);
    // The first call asks for the size, the second fills a list of zero-terminated names.
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) } == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len) } == 0 {
        return Vec::new();
    }
    buf.split(|&c| c == 0).filter(|name| !name.is_empty()).map(String::from_utf16_lossy).collect()
}

#[cfg(not(windows))]
fn system_languages() -> Vec<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"].iter().filter_map(|k| std::env::var(k).ok()).find(|v| !v.is_empty()).into_iter().collect()
}

/// Translate an interface string. Text without a translation is shown in English.
pub fn t(en: &'static str) -> &'static str {
    catalog().get(en).copied().unwrap_or(en)
}

/// Translate a message and fill each `{}` in order.
pub fn tf(en: &'static str, args: &[&dyn Display]) -> String {
    fill(t(en), args)
}

fn fill(pattern: &str, args: &[&dyn Display]) -> String {
    let mut out = String::new();
    let mut args = args.iter();
    let mut parts = pattern.split("{}");
    out.push_str(parts.next().unwrap_or_default());
    for part in parts {
        if let Some(arg) = args.next() {
            out.push_str(&arg.to_string());
        }
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fill_keeps_braces_inside_arguments() {
        assert_eq!(fill("Loaded {}; {} error(s)", &[&"a{}b", &2]), "Loaded a{}b; 2 error(s)");
    }

    #[test]
    fn every_interface_string_is_translated() {
        // Names that are the same in every language.
        const SAME: [&str; 1] = ["Git"];
        let es = load(&["es".into()]);
        let sources = [include_str!("menu.rs"), include_str!("commands.rs"), include_str!("ui.rs"), include_str!("panels.rs"), include_str!("main.rs")];
        for call in [" t(\"", "(t(\"", "::t(\"", "tf(\"", "item(\"", "check(\"", "sub(\"", "grey(\"", "scheme(\"", "beside(\"", "splitter(\"", "side(\"", "heading(\"", "push_button(p, \"", "check(p, \""] {
            for source in sources {
                for rest in source.split(call).skip(1) {
                    let text = rest.replace("\\\"", "\u{1}");
                    let text = text.split('"').next().unwrap().replace('\u{1}', "\"");
                    assert!(SAME.contains(&text.as_str()) || es.contains_key(text.as_str()), "no Spanish text for {text:?}");
                }
            }
        }
    }

    #[test]
    fn catalogs_only_translate_known_phrases_and_keep_placeholders() {
        let known = load(&["es".into()]);
        for (code, kate, extra) in LANGUAGES {
            assert!(!kate.is_empty(), "{code} is empty");
            for line in kate.lines().chain(extra.lines()) {
                let (en, translated) = line.split_once('\t').unwrap_or_else(|| panic!("{code}: {line:?} has no tab"));
                assert!(known.contains_key(en), "{code}: Crate does not use {en:?}");
                assert!(!translated.trim().is_empty(), "{code}: {en:?} is empty");
                assert_eq!(en.matches("{}").count(), translated.matches("{}").count(), "{code}: {en:?}");
            }
        }
    }

    #[test]
    fn language_tags_find_the_right_catalog() {
        for (tag, code) in [
            ("es-ES", "es"),
            ("de_DE.UTF-8", "de"),
            ("pt-BR", "pt_BR"),
            ("pt-PT", "pt"),
            ("zh-CN", "zh_CN"),
            ("zh-Hans-HK", "zh_CN"),
            ("zh-Hant-HK", "zh_TW"),
            ("zh_TW", "zh_TW"),
            ("ca-ES-valencia", "ca@valencia"),
            ("sr-Latn-RS", "sr@latin"),
            ("sr-Cyrl-BA", "sr@ijekavian"),
            ("sr@ijekavianlatin", "sr@ijekavianlatin"),
            ("uz-Cyrl-UZ", "uz@cyrillic"),
            ("nb-NO", "nb"),
            ("en-GB", "en_GB"),
        ] {
            assert_eq!(code_for(tag), code, "{tag}");
            assert!(LANGUAGES.iter().any(|(c, ..)| *c == code), "no catalog for {code}");
        }
        let first = |tags: &[&str]| load(&tags.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert!(first(&["en-US", "de-DE"]).is_empty(), "English comes first");
        assert!(first(&["ar-SA"]).is_empty(), "right-to-left languages stay in English");
        assert!(first(&["pa-Arab-PK"]).is_empty());
        assert_eq!(first(&["he-IL", "fr-FR"]), first(&["fr"]), "the next preference is used");
    }
}
