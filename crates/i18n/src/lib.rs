//! Localisation catalogue for DeviceLab.
//!
//! Fluent files under `locales/` are compiled into the binary. The canonical
//! string set is `en.ftl`; [`Catalogue::coverage`] measures every locale
//! against it instead of assuming that a file which parses is complete. A
//! `Partial` status is therefore a measurement, not a permanent label.
//!
//! Translation policy:
//!
//! * A missing message falls back to English, then to the message id. The UI
//!   never shows a blank string.
//! * Direction and script are data, not a guess from the language name.
//! * Messages are argument-free by design so the HTTP API can hand the same
//!   values to the browser and the PDF writer without a client-side formatter.
//!   Counts are composed in the view (`"12" + " " + label`), which keeps the
//!   number outside the translated string and avoids Arabic plural rules being
//!   applied to a sentence that has no plural form.
//!
//! Adding a language is one file plus one entry in [`LOCALES`]; the coverage
//! test fails until the file parses and contains no unknown keys.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use fluent_bundle::{FluentBundle, FluentResource};
use serde::{Deserialize, Serialize};
use unic_langid::LanguageIdentifier;

/// Direction of a script, used by the UI and the report layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextDirection {
    Ltr,
    Rtl,
}

impl TextDirection {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ltr => "ltr",
            Self::Rtl => "rtl",
        }
    }
}

/// Editorial status of a locale. `Draft` means the strings are present but
/// have not had a native-speaker review; `Partial` means coverage is below
/// 100%; `Reviewed` means a human signed off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReviewStatus {
    Reviewed,
    Draft,
    Partial,
}

/// Static metadata for one supported locale.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locale {
    /// BCP-47 code used on the wire and in file names.
    pub code: &'static str,
    /// Name in the language itself.
    pub native_name: &'static str,
    /// Name in English, for the language picker.
    pub english_name: &'static str,
    pub direction: TextDirection,
    pub status: ReviewStatus,
}

/// The sixteen locales required by the product specification.
pub const LOCALES: [Locale; 16] = [
    Locale {
        code: "en",
        native_name: "English",
        english_name: "English",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Reviewed,
    },
    Locale {
        code: "ar",
        native_name: "العربية",
        english_name: "Arabic",
        direction: TextDirection::Rtl,
        status: ReviewStatus::Reviewed,
    },
    Locale {
        code: "fr",
        native_name: "Français",
        english_name: "French",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "de",
        native_name: "Deutsch",
        english_name: "German",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "es",
        native_name: "Español",
        english_name: "Spanish",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "it",
        native_name: "Italiano",
        english_name: "Italian",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "pt",
        native_name: "Português",
        english_name: "Portuguese",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "zh-CN",
        native_name: "简体中文",
        english_name: "Chinese (Simplified)",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "zh-TW",
        native_name: "繁體中文",
        english_name: "Chinese (Traditional)",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "ja",
        native_name: "日本語",
        english_name: "Japanese",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "ko",
        native_name: "한국어",
        english_name: "Korean",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "ru",
        native_name: "Русский",
        english_name: "Russian",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "tr",
        native_name: "Türkçe",
        english_name: "Turkish",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "hi",
        native_name: "हिन्दी",
        english_name: "Hindi",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "ur",
        native_name: "اردو",
        english_name: "Urdu",
        direction: TextDirection::Rtl,
        status: ReviewStatus::Draft,
    },
    Locale {
        code: "id",
        native_name: "Bahasa Indonesia",
        english_name: "Indonesian",
        direction: TextDirection::Ltr,
        status: ReviewStatus::Draft,
    },
];

/// Locale used when nothing better is available, and the canonical key set.
pub const FALLBACK: &str = "en";

const SOURCES: [(&str, &str); 16] = [
    ("en", include_str!("../locales/en.ftl")),
    ("ar", include_str!("../locales/ar.ftl")),
    ("fr", include_str!("../locales/fr.ftl")),
    ("de", include_str!("../locales/de.ftl")),
    ("es", include_str!("../locales/es.ftl")),
    ("it", include_str!("../locales/it.ftl")),
    ("pt", include_str!("../locales/pt.ftl")),
    ("zh-CN", include_str!("../locales/zh-CN.ftl")),
    ("zh-TW", include_str!("../locales/zh-TW.ftl")),
    ("ja", include_str!("../locales/ja.ftl")),
    ("ko", include_str!("../locales/ko.ftl")),
    ("ru", include_str!("../locales/ru.ftl")),
    ("tr", include_str!("../locales/tr.ftl")),
    ("hi", include_str!("../locales/hi.ftl")),
    ("ur", include_str!("../locales/ur.ftl")),
    ("id", include_str!("../locales/id.ftl")),
];

#[derive(Debug, thiserror::Error)]
pub enum I18nError {
    #[error("unknown locale '{0}'")]
    UnknownLocale(String),
    #[error("locale '{locale}' has invalid Fluent syntax: {detail}")]
    Syntax { locale: String, detail: String },
    #[error("locale '{locale}' repeats message '{key}'")]
    Duplicate { locale: String, key: String },
    #[error("locale '{locale}' defines '{key}', which is not in the canonical catalogue")]
    UnknownKey { locale: String, key: String },
    #[error("the canonical locale '{0}' is missing")]
    MissingCanonical(String),
}

/// Real coverage of one locale against the canonical key set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Coverage {
    pub code: String,
    pub native_name: String,
    pub english_name: String,
    pub direction: TextDirection,
    pub status: ReviewStatus,
    pub canonical: usize,
    pub translated: usize,
    pub missing: usize,
    /// Translated / canonical, 0.0..=100.0.
    pub percent: f64,
    /// Keys defined in the locale but absent from the canonical file. A typo
    /// shows up here instead of silently rendering an untranslated key.
    pub unknown_keys: Vec<String>,
}

impl Coverage {
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.missing == 0 && self.unknown_keys.is_empty()
    }
}

/// Loaded Fluent bundles plus the canonical key set.
pub struct Catalogue {
    bundles: BTreeMap<String, FluentBundle<FluentResource>>,
    locales: BTreeMap<String, Locale>,
    canonical: BTreeSet<String>,
    key_sets: BTreeMap<String, BTreeSet<String>>,
}

impl Catalogue {
    /// Parse every embedded locale. Fails on syntax errors, duplicate ids and
    /// unknown keys, because a catalogue that silently drops a message is
    /// worse than one that refuses to start.
    pub fn load() -> Result<Self, I18nError> {
        Self::from_sources(&SOURCES)
    }

    /// Parse a caller-supplied locale set. Production always passes
    /// [`SOURCES`]; tests use it to exercise partial catalogues without
    /// shipping a deliberately incomplete locale.
    fn from_sources(sources: &[(&'static str, &'static str)]) -> Result<Self, I18nError> {
        let mut parsed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for (code, source) in sources {
            let resource =
                FluentResource::try_new((*source).to_owned()).map_err(|(_, errors)| {
                    I18nError::Syntax {
                        locale: (*code).to_owned(),
                        detail: errors
                            .into_iter()
                            .map(|error| error.to_string())
                            .collect::<Vec<_>>()
                            .join("; "),
                    }
                })?;
            let mut keys = BTreeSet::new();
            for entry in resource.entries() {
                if let fluent_syntax::ast::Entry::Message(message) = entry {
                    let key = message.id.name.to_owned();
                    if !keys.insert(key.clone()) {
                        return Err(I18nError::Duplicate {
                            locale: (*code).to_owned(),
                            key,
                        });
                    }
                }
            }
            parsed.insert((*code).to_owned(), keys);
        }

        let canonical = parsed
            .get(FALLBACK)
            .cloned()
            .ok_or_else(|| I18nError::MissingCanonical(FALLBACK.to_owned()))?;

        let mut bundles = BTreeMap::new();
        let mut locales = BTreeMap::new();
        for (code, source) in sources {
            let resource =
                FluentResource::try_new((*source).to_owned()).map_err(|(_, errors)| {
                    I18nError::Syntax {
                        locale: (*code).to_owned(),
                        detail: errors
                            .into_iter()
                            .map(|error| error.to_string())
                            .collect::<Vec<_>>()
                            .join("; "),
                    }
                })?;
            let langid = LanguageIdentifier::from_str(code)
                .map_err(|_| I18nError::UnknownLocale((*code).to_owned()))?;
            let mut bundle = FluentBundle::new(vec![langid]);
            // Overlaps are already rejected; any remaining error (an attribute
            // clash) is still a defect worth surfacing.
            bundle
                .add_resource(resource)
                .map_err(|errors| I18nError::Syntax {
                    locale: (*code).to_owned(),
                    detail: errors
                        .into_iter()
                        .map(|error| error.to_string())
                        .collect::<Vec<_>>()
                        .join("; "),
                })?;
            bundles.insert((*code).to_owned(), bundle);
            if let Some(locale) = LOCALES.iter().find(|locale| locale.code == *code).copied() {
                locales.insert((*code).to_owned(), locale);
            }
        }

        let catalogue = Self {
            bundles,
            locales,
            canonical,
            key_sets: parsed,
        };
        catalogue.validate()?;
        Ok(catalogue)
    }

    /// Reject keys that exist in a translation but not in English. Called by
    /// `load`, and exposed so a CI check can name the offending file.
    fn validate(&self) -> Result<(), I18nError> {
        for code in self.bundles.keys() {
            if code == FALLBACK {
                continue;
            }
            for key in self.keys(code) {
                if !self.canonical.contains(&key) {
                    return Err(I18nError::UnknownKey {
                        locale: code.clone(),
                        key,
                    });
                }
            }
        }
        Ok(())
    }

    /// Message ids present in a locale's source.
    #[must_use]
    pub fn keys(&self, locale: &str) -> BTreeSet<String> {
        self.key_sets.get(locale).cloned().unwrap_or_default()
    }

    /// Translate `key`. Falls back to English, then to the key itself.
    #[must_use]
    pub fn t(&self, locale: &str, key: &str) -> String {
        for candidate in [locale, FALLBACK] {
            if let Some(bundle) = self.bundles.get(candidate)
                && let Some(message) = bundle.get_message(key)
                && let Some(pattern) = message.value()
            {
                let mut errors = Vec::new();
                let value = bundle.format_pattern(pattern, None, &mut errors);
                if errors.is_empty() || !value.is_empty() {
                    return value.into_owned();
                }
            }
        }
        key.to_owned()
    }

    /// Every canonical key rendered in `locale`, falling back per key. This is
    /// the payload the HTTP API serves to the browser.
    #[must_use]
    pub fn messages(&self, locale: &str) -> BTreeMap<String, String> {
        self.canonical
            .iter()
            .map(|key| (key.clone(), self.t(locale, key)))
            .collect()
    }

    /// Direction for a locale, defaulting to LTR for unknown codes.
    #[must_use]
    pub fn direction(&self, locale: &str) -> TextDirection {
        self.locales
            .get(locale)
            .map_or(TextDirection::Ltr, |locale| locale.direction)
    }

    #[must_use]
    pub fn locale(&self, code: &str) -> Option<Locale> {
        self.locales.get(code).copied()
    }

    #[must_use]
    pub fn is_supported(&self, code: &str) -> bool {
        self.locales.contains_key(code)
    }

    /// Coverage for one locale.
    #[must_use]
    pub fn coverage(&self, code: &str) -> Option<Coverage> {
        let locale = self.locales.get(code)?;
        let keys = self.keys(code);
        let translated = keys
            .iter()
            .filter(|key| self.canonical.contains(*key))
            .count();
        let unknown_keys = keys
            .iter()
            .filter(|key| !self.canonical.contains(*key))
            .cloned()
            .collect();
        let canonical = self.canonical.len();
        Some(Coverage {
            code: code.to_owned(),
            native_name: locale.native_name.to_owned(),
            english_name: locale.english_name.to_owned(),
            direction: locale.direction,
            status: locale.status,
            canonical,
            translated,
            missing: canonical.saturating_sub(translated),
            percent: if canonical == 0 {
                0.0
            } else {
                translated as f64 / canonical as f64 * 100.0
            },
            unknown_keys,
        })
    }

    /// Coverage for every supported locale, in catalogue order.
    #[must_use]
    pub fn all_coverage(&self) -> Vec<Coverage> {
        LOCALES
            .iter()
            .filter_map(|locale| self.coverage(locale.code))
            .collect()
    }

    /// Pick the best supported locale from an `Accept-Language` header.
    /// Handles bare codes, region variants (`ar-EG` → `ar`), Chinese scripts
    /// (`zh-Hant` → `zh-TW`) and q-values. Unknown codes are skipped.
    #[must_use]
    pub fn negotiate(&self, accept_language: &str) -> String {
        let mut ranked: Vec<(f32, usize, &str)> = Vec::new();
        for (position, part) in accept_language.split(',').enumerate() {
            let mut pieces = part.trim().split(';');
            let tag = pieces.next().unwrap_or("").trim();
            if tag.is_empty() || tag == "*" {
                continue;
            }
            let quality = pieces
                .find_map(|piece| {
                    piece
                        .trim()
                        .strip_prefix("q=")
                        .and_then(|value| value.parse::<f32>().ok())
                })
                .unwrap_or(1.0);
            let normalised = normalise_tag(tag);
            if let Some(code) = normalised {
                ranked.push((quality, position, code));
            }
        }
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        ranked
            .first()
            .map_or_else(|| FALLBACK.to_owned(), |(_, _, code)| (*code).to_owned())
    }
}

/// Map a BCP-47 tag onto one of the sixteen catalogue codes.
fn normalise_tag(tag: &str) -> Option<&'static str> {
    let lowered = tag.to_ascii_lowercase();
    let base = lowered.split('-').next().unwrap_or("");
    // Chinese needs the script or region to choose between the two files.
    if base == "zh" {
        let traditional = lowered.contains("hant")
            || lowered.contains("-tw")
            || lowered.contains("-hk")
            || lowered.contains("-mo");
        return Some(if traditional { "zh-TW" } else { "zh-CN" });
    }
    LOCALES
        .iter()
        .find(|locale| locale.code.eq_ignore_ascii_case(&lowered))
        .map(|locale| locale.code)
        .or_else(|| {
            LOCALES
                .iter()
                .find(|locale| {
                    locale
                        .code
                        .split('-')
                        .next()
                        .is_some_and(|code| code.eq_ignore_ascii_case(base))
                })
                .map(|locale| locale.code)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> Catalogue {
        Catalogue::load().expect("the embedded catalogue must parse")
    }

    #[test]
    fn all_sixteen_locales_load_and_parse() {
        let catalogue = catalogue();
        assert_eq!(LOCALES.len(), 16);
        for locale in LOCALES {
            assert!(
                catalogue.is_supported(locale.code),
                "{} is listed but not loaded",
                locale.code
            );
            assert!(!locale.native_name.is_empty());
            assert!(!locale.english_name.is_empty());
        }
    }

    #[test]
    fn locale_codes_are_unique() {
        let mut seen = BTreeSet::new();
        for locale in LOCALES {
            assert!(seen.insert(locale.code), "duplicate {}", locale.code);
        }
    }

    #[test]
    fn english_and_arabic_are_complete_and_every_locale_renders() {
        let catalogue = catalogue();
        let canonical = catalogue.coverage("en").unwrap().canonical;
        assert!(canonical >= 268, "the canonical set shrank to {canonical}");
        for code in ["en", "ar"] {
            let coverage = catalogue.coverage(code).unwrap();
            assert!(coverage.is_complete(), "{code} is incomplete: {coverage:?}");
            assert_eq!(coverage.percent, 100.0, "{code}");
        }
        for locale in LOCALES {
            let coverage = catalogue.coverage(locale.code).unwrap();
            assert!(
                coverage.unknown_keys.is_empty(),
                "{} defines keys outside the canonical set: {:?}",
                locale.code,
                coverage.unknown_keys
            );
            assert_eq!(
                coverage.translated + coverage.missing,
                canonical,
                "{} coverage does not add up",
                locale.code
            );
            // A draft locale may leave a new key untranslated. It must still
            // render real English text through the per-key fallback, never the
            // raw message id and never an empty string.
            for key in &catalogue.canonical {
                let rendered = catalogue.t(locale.code, key);
                assert_ne!(rendered, *key, "{} rendered the raw key {key}", locale.code);
                assert!(!rendered.is_empty(), "{} rendered {key} empty", locale.code);
            }
        }
    }

    #[test]
    fn partial_locales_report_real_numbers() {
        let sources: [(&str, &str); 2] = [
            ("en", "alpha = One\nbeta = Two\ngamma = Three\n"),
            ("ja", "alpha = 一\n"),
        ];
        let catalogue = Catalogue::from_sources(&sources).unwrap();
        let coverage = catalogue.coverage("ja").unwrap();
        assert_eq!(coverage.canonical, 3);
        assert_eq!(coverage.translated, 1);
        assert_eq!(coverage.missing, 2);
        assert!((coverage.percent - 100.0 / 3.0).abs() < 1e-9);
        assert!(!coverage.is_complete());
        assert!(coverage.unknown_keys.is_empty());
        assert_eq!(coverage.translated + coverage.missing, coverage.canonical);
    }

    #[test]
    fn no_locale_defines_an_unknown_key() {
        let catalogue = catalogue();
        for coverage in catalogue.all_coverage() {
            assert!(
                coverage.unknown_keys.is_empty(),
                "{} has unknown keys: {:?}",
                coverage.code,
                coverage.unknown_keys
            );
        }
    }

    #[test]
    fn arabic_and_urdu_are_rtl() {
        let catalogue = catalogue();
        assert_eq!(catalogue.direction("ar"), TextDirection::Rtl);
        assert_eq!(catalogue.direction("ur"), TextDirection::Rtl);
        assert_eq!(catalogue.direction("en"), TextDirection::Ltr);
        assert_eq!(catalogue.direction("zh-CN"), TextDirection::Ltr);
    }

    #[test]
    fn every_canonical_key_renders_non_empty_text() {
        let catalogue = catalogue();
        for key in catalogue.keys("en") {
            let value = catalogue.t("en", &key);
            assert!(!value.is_empty(), "{key} rendered empty");
            assert_ne!(value, key, "{key} is not translated in English");
        }
    }

    #[test]
    fn missing_translation_falls_back_to_english() {
        let sources: [(&str, &str); 2] =
            [("en", "alpha = One\nbeta = Two\n"), ("ja", "alpha = 一\n")];
        let catalogue = Catalogue::from_sources(&sources).unwrap();
        assert_eq!(catalogue.t("ja", "alpha"), "一");
        assert_eq!(catalogue.t("ja", "beta"), "Two");
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let sources: [(&str, &str); 2] = [
            ("en", "alpha = One\n"),
            ("ja", "alpha = 一\nextra = 余分\n"),
        ];
        let error = Catalogue::from_sources(&sources)
            .err()
            .expect("an unknown key must be rejected");
        assert!(matches!(error, I18nError::UnknownKey { .. }), "{error:?}");
    }

    #[test]
    fn unknown_key_returns_the_key() {
        let catalogue = catalogue();
        assert_eq!(catalogue.t("en", "does-not-exist"), "does-not-exist");
    }

    #[test]
    fn unknown_locale_falls_back_to_english() {
        let catalogue = catalogue();
        assert_eq!(
            catalogue.t("xx", "nav-dashboard"),
            catalogue.t("en", "nav-dashboard")
        );
        assert_eq!(catalogue.direction("xx"), TextDirection::Ltr);
        assert!(catalogue.coverage("xx").is_none());
    }

    #[test]
    fn messages_cover_the_full_canonical_set() {
        let catalogue = catalogue();
        let messages = catalogue.messages("ar");
        assert_eq!(messages.len(), catalogue.keys("en").len());
        assert!(messages.values().all(|value| !value.is_empty()));
    }

    #[test]
    fn accept_language_negotiation_prefers_quality_then_order() {
        let catalogue = catalogue();
        assert_eq!(catalogue.negotiate("ar-EG,ar;q=0.9,en;q=0.8"), "ar");
        assert_eq!(catalogue.negotiate("fr-FR,fr;q=0.9"), "fr");
        assert_eq!(catalogue.negotiate("de;q=0.4, ja;q=0.9"), "ja");
        assert_eq!(catalogue.negotiate("zh-Hant"), "zh-TW");
        assert_eq!(catalogue.negotiate("zh-Hans-CN"), "zh-CN");
        assert_eq!(catalogue.negotiate("xx-YY,en;q=0.1"), "en");
        assert_eq!(catalogue.negotiate(""), "en");
        assert_eq!(catalogue.negotiate("*"), "en");
    }

    #[test]
    fn coverage_percentages_are_bounded() {
        let catalogue = catalogue();
        for coverage in catalogue.all_coverage() {
            assert!((0.0..=100.0).contains(&coverage.percent));
            assert_eq!(coverage.translated + coverage.missing, coverage.canonical);
        }
    }

    #[test]
    fn direction_is_serialised_in_lowercase() {
        let json = serde_json::to_string(&TextDirection::Rtl).unwrap();
        assert_eq!(json, "\"rtl\"");
    }
}
