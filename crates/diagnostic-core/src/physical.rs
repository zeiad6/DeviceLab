//! Physical inspection findings, entered by a person.
//!
//! Nothing in this module observes hardware. Every value comes from an
//! operator or a technician filling in a checklist, which is why
//! [`InspectionFinding::NotInspected`] is the default and why
//! [`PhysicalInspection::verdict`] never reports a pass for an area that was
//! not inspected. A report must be able to distinguish "the software looked and
//! found this intact" from "a person recorded this intact", and the only way to
//! do that is to keep the two in separate fields — the `source` string on the
//! measurement and evidence produced from this data is always
//! `operator-entered`.

use std::fmt;

use serde::{Deserialize, Serialize};

/// Areas a physical inspection covers. The list is deliberately closed: an
/// unknown area is a parsing error rather than a silent extra, because a
/// checklist that quietly accepts new areas cannot be audited later.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionArea {
    /// Housing, chassis and case.
    Enclosure,
    /// Panel and glass.
    Screen,
    /// Keyboard and its deck.
    Keyboard,
    /// Touchpad or pointing surface.
    Touchpad,
    /// External connectors and ports.
    Ports,
    /// Hinges, lids and moving joints.
    Hinges,
    /// Fasteners and evidence of prior opening.
    Fasteners,
    /// Liquid-contact indicators.
    LiquidIndicators,
    /// Cooling path: vents, grilles and fins.
    Cooling,
    /// Battery bay and its contacts.
    BatteryBay,
    /// Cameras and their lenses.
    Cameras,
}

impl InspectionArea {
    /// All areas in a stable order, for rendering an empty checklist.
    pub const ALL: &'static [InspectionArea] = &[
        Self::Enclosure,
        Self::Screen,
        Self::Keyboard,
        Self::Touchpad,
        Self::Ports,
        Self::Hinges,
        Self::Fasteners,
        Self::LiquidIndicators,
        Self::Cooling,
        Self::BatteryBay,
        Self::Cameras,
    ];

    /// Machine-readable identifier, also used in reports and CLI JSON.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Enclosure => "enclosure",
            Self::Screen => "screen",
            Self::Keyboard => "keyboard",
            Self::Touchpad => "touchpad",
            Self::Ports => "ports",
            Self::Hinges => "hinges",
            Self::Fasteners => "fasteners",
            Self::LiquidIndicators => "liquid_indicators",
            Self::Cooling => "cooling",
            Self::BatteryBay => "battery_bay",
            Self::Cameras => "cameras",
        }
    }

    /// English label for a report.
    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Enclosure => "Enclosure and chassis",
            Self::Screen => "Screen and glass",
            Self::Keyboard => "Keyboard",
            Self::Touchpad => "Touchpad",
            Self::Ports => "Ports and connectors",
            Self::Hinges => "Hinges and joints",
            Self::Fasteners => "Fasteners and seals",
            Self::LiquidIndicators => "Liquid indicators",
            Self::Cooling => "Cooling path",
            Self::BatteryBay => "Battery bay",
            Self::Cameras => "Cameras",
        }
    }

    /// Arabic label for a report.
    #[must_use]
    pub const fn label_ar(self) -> &'static str {
        match self {
            Self::Enclosure => "الهيكل والغلاف",
            Self::Screen => "الشاشة والزجاج",
            Self::Keyboard => "لوحة المفاتيح",
            Self::Touchpad => "لوحة اللمس",
            Self::Ports => "المنافذ والموصولات",
            Self::Hinges => "المفصلات والأغطية",
            Self::Fasteners => "المثبتات والأختام",
            Self::LiquidIndicators => "مؤشرات السوائل",
            Self::Cooling => "مسار التبريد",
            Self::BatteryBay => "حجرة البطارية",
            Self::Cameras => "الكاميرات",
        }
    }
}

impl fmt::Display for InspectionArea {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a person recorded for one area.
///
/// The declaration order is the severity order, so
/// [`PhysicalInspection::worst`] can take the most severe finding without a
/// lookup table. It is a semantic promise, not a cosmetic one: `Intact` sitting
/// above `Uncertain` would let a checklist with one unresolved area report a
/// pass, and `Missing` sitting below `Damaged` would report a missing part as a
/// mere warning.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum InspectionFinding {
    /// Nobody looked. Never a pass, never a warning — just a coverage gap.
    #[default]
    NotInspected,
    /// Nothing wrong found.
    Intact,
    /// Expected wear for the age, not a defect.
    MinorWear,
    /// The area is uncertain and needs a second look.
    Uncertain,
    /// Damage was found.
    Damaged,
    /// The part is absent.
    Missing,
    /// Evidence of liquid contact.
    LiquidEvidence,
}

impl InspectionFinding {
    /// Machine-readable identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotInspected => "not_inspected",
            Self::Uncertain => "uncertain",
            Self::MinorWear => "minor_wear",
            Self::Intact => "intact",
            Self::Missing => "missing",
            Self::Damaged => "damaged",
            Self::LiquidEvidence => "liquid_evidence",
        }
    }

    /// English label for a report.
    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::NotInspected => "not inspected",
            Self::Uncertain => "uncertain, needs a second look",
            Self::MinorWear => "wear consistent with age",
            Self::Intact => "intact",
            Self::Missing => "missing",
            Self::Damaged => "damaged",
            Self::LiquidEvidence => "evidence of liquid contact",
        }
    }

    /// Arabic label for a report.
    #[must_use]
    pub const fn label_ar(self) -> &'static str {
        match self {
            Self::NotInspected => "لم يُفحص",
            Self::Uncertain => "غير مؤكد، يحتاج فحصاً ثانياً",
            Self::MinorWear => "تآكل متوافق مع العمر",
            Self::Intact => "سليم",
            Self::Missing => "مفقود",
            Self::Damaged => "متضرر",
            Self::LiquidEvidence => "أثر تلامس سوائل",
        }
    }
}

impl fmt::Display for InspectionFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One recorded area.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InspectionItem {
    pub area: InspectionArea,
    #[serde(default)]
    pub finding: InspectionFinding,
    /// Free text from the inspector. Never interpreted by code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A completed checklist.
///
/// Parsing is strict on purpose: an unknown area, a duplicate area, or a
/// finding that is not one of the seven above is refused rather than dropped, so
/// an operator typo cannot quietly widen coverage.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalInspection {
    /// Who performed the inspection, when they chose to give a name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspected_by: Option<String>,
    /// Areas recorded. Missing areas are [`InspectionFinding::NotInspected`].
    #[serde(default)]
    pub items: Vec<InspectionItem>,
}

/// Why a checklist was refused.
#[derive(Debug, thiserror::Error)]
pub enum InspectionError {
    #[error("unknown inspection area '{0}'")]
    UnknownArea(String),
    #[error("unknown inspection finding '{0}'")]
    UnknownFinding(String),
    #[error("area '{0}' is recorded twice")]
    DuplicateArea(String),
    #[error("physical inspection is not a JSON object")]
    NotAnObject,
}

impl PhysicalInspection {
    /// Parse an operator-supplied checklist.
    ///
    /// # Errors
    /// Returns an error for malformed JSON, an unknown area, a duplicate area or
    /// an unknown finding. Nothing is guessed and nothing is dropped.
    pub fn from_json(text: &str) -> Result<Self, InspectionError> {
        // serde gives useful errors for shape problems; the area and finding
        // vocabularies are checked here so a typo cannot widen coverage.
        let raw: RawInspection =
            serde_json::from_str(text).map_err(|_| InspectionError::NotAnObject)?;
        let mut items: Vec<InspectionItem> = Vec::with_capacity(raw.items.len());
        for item in raw.items {
            let area = InspectionArea::from_str_exact(&item.area)?;
            let finding = item
                .finding
                .map(|f| InspectionFinding::from_str_exact(&f))
                .transpose()?
                .unwrap_or(InspectionFinding::NotInspected);
            if items.iter().any(|existing| existing.area == area) {
                return Err(InspectionError::DuplicateArea(area.as_str().to_owned()));
            }
            items.push(InspectionItem {
                area,
                finding,
                note: item.note,
            });
        }
        Ok(Self {
            inspected_by: raw.inspected_by,
            items,
        })
    }

    /// Build a checklist from typed items, refusing duplicates.
    ///
    /// # Errors
    /// Returns [`InspectionError::DuplicateArea`] when an area repeats.
    pub fn from_items(items: Vec<InspectionItem>) -> Result<Self, InspectionError> {
        for (index, item) in items.iter().enumerate() {
            if items[..index]
                .iter()
                .any(|earlier| earlier.area == item.area)
            {
                return Err(InspectionError::DuplicateArea(
                    item.area.as_str().to_owned(),
                ));
            }
        }
        Ok(Self {
            inspected_by: None,
            items,
        })
    }

    /// The finding for one area, defaulting to not inspected.
    #[must_use]
    pub fn finding(&self, area: InspectionArea) -> InspectionFinding {
        self.items
            .iter()
            .find(|item| item.area == area)
            .map_or(InspectionFinding::NotInspected, |item| item.finding)
    }

    /// Areas recorded at all, in a stable order.
    #[must_use]
    pub fn recorded_areas(&self) -> Vec<InspectionArea> {
        InspectionArea::ALL
            .iter()
            .copied()
            .filter(|area| self.items.iter().any(|item| item.area == *area))
            .collect()
    }

    /// How many of the areas were actually looked at.
    #[must_use]
    pub fn inspected_count(&self) -> usize {
        self.items
            .iter()
            .filter(|item| item.finding != InspectionFinding::NotInspected)
            .count()
    }

    /// Whether any area was recorded as inspected at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.inspected_count() == 0
    }

    /// The most severe finding in the checklist, or `None` when nothing was
    /// inspected.
    #[must_use]
    pub fn worst(&self) -> Option<InspectionFinding> {
        self.items
            .iter()
            .filter(|item| item.finding != InspectionFinding::NotInspected)
            .map(|item| item.finding)
            .max()
    }
}

/// Wire shape, so that a malformed area string is reported by name instead of
/// being accepted by a permissive `#[serde(other)]`.
#[derive(Debug, Deserialize)]
struct RawInspection {
    #[serde(default)]
    inspected_by: Option<String>,
    #[serde(default)]
    items: Vec<RawItem>,
}

#[derive(Debug, Deserialize)]
struct RawItem {
    area: String,
    #[serde(default)]
    finding: Option<String>,
    #[serde(default)]
    note: Option<String>,
}

/// Helpers that refuse anything outside the closed vocabularies.
trait FromStrExact: Sized {
    fn from_str_exact(value: &str) -> Result<Self, InspectionError>;
}

impl FromStrExact for InspectionArea {
    fn from_str_exact(value: &str) -> Result<Self, InspectionError> {
        InspectionArea::ALL
            .iter()
            .copied()
            .find(|area| area.as_str() == value)
            .ok_or_else(|| InspectionError::UnknownArea(value.to_owned()))
    }
}

impl FromStrExact for InspectionFinding {
    fn from_str_exact(value: &str) -> Result<Self, InspectionError> {
        const ALL: &[InspectionFinding] = &[
            InspectionFinding::NotInspected,
            InspectionFinding::Uncertain,
            InspectionFinding::MinorWear,
            InspectionFinding::Intact,
            InspectionFinding::Missing,
            InspectionFinding::Damaged,
            InspectionFinding::LiquidEvidence,
        ];
        ALL.iter()
            .copied()
            .find(|finding| finding.as_str() == value)
            .ok_or_else(|| InspectionError::UnknownFinding(value.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checklist(items: &[(&str, &str)]) -> PhysicalInspection {
        let json_items = items
            .iter()
            .map(|(area, finding)| format!(r#"{{"area":"{area}","finding":"{finding}"}}"#))
            .collect::<Vec<_>>()
            .join(",");
        let text = format!(r#"{{"items":[{json_items}]}}"#);
        PhysicalInspection::from_json(&text).expect("a valid checklist")
    }

    #[test]
    fn severity_order_never_lets_a_good_hide_an_open_question() {
        // The whole point of the declaration order: an unresolved area must
        // outrank an intact one, and a missing part must outrank damage.
        assert!(InspectionFinding::Uncertain > InspectionFinding::Intact);
        assert!(InspectionFinding::Uncertain > InspectionFinding::MinorWear);
        assert!(InspectionFinding::Missing > InspectionFinding::Damaged);
        assert!(InspectionFinding::LiquidEvidence > InspectionFinding::Missing);
        assert!(InspectionFinding::Intact > InspectionFinding::NotInspected);
    }

    #[test]
    fn worst_takes_the_most_severe_recorded_finding() {
        let mixed = checklist(&[
            ("enclosure", "intact"),
            ("screen", "damaged"),
            ("keyboard", "uncertain"),
        ]);
        assert_eq!(mixed.worst(), Some(InspectionFinding::Damaged));

        let one_open = checklist(&[("enclosure", "intact"), ("keyboard", "uncertain")]);
        assert_eq!(one_open.worst(), Some(InspectionFinding::Uncertain));

        let wet = checklist(&[("liquid_indicators", "liquid_evidence")]);
        assert_eq!(wet.worst(), Some(InspectionFinding::LiquidEvidence));
    }

    #[test]
    fn an_uninspected_area_never_outranks_a_recorded_one() {
        let with_gap = checklist(&[("enclosure", "intact")]);
        assert_eq!(with_gap.worst(), Some(InspectionFinding::Intact));
        assert_eq!(
            with_gap.finding(InspectionArea::Screen),
            InspectionFinding::NotInspected
        );
        assert_eq!(with_gap.recorded_areas(), vec![InspectionArea::Enclosure]);
        assert_eq!(with_gap.inspected_count(), 1);
        assert!(!with_gap.is_empty());

        let empty = checklist(&[]);
        assert_eq!(empty.worst(), None);
        assert!(empty.is_empty());
        assert_eq!(empty.inspected_count(), 0);
    }

    #[test]
    fn a_recorded_not_inspected_entry_is_a_real_gap_not_a_pass() {
        let explicit = PhysicalInspection::from_json(
            r#"{"items":[{"area":"enclosure","finding":"not_inspected"}]}"#,
        )
        .expect("valid");
        assert_eq!(
            explicit.finding(InspectionArea::Enclosure),
            InspectionFinding::NotInspected
        );
        assert!(explicit.is_empty());
        assert_eq!(explicit.worst(), None);
    }

    #[test]
    fn the_area_vocabulary_is_closed_and_round_trips() {
        for area in InspectionArea::ALL {
            assert_eq!(
                InspectionArea::from_str_exact(area.as_str()).unwrap(),
                *area
            );
        }
        assert!(InspectionArea::from_str_exact("chassis").is_err());
        for finding in [
            InspectionFinding::NotInspected,
            InspectionFinding::Intact,
            InspectionFinding::MinorWear,
            InspectionFinding::Uncertain,
            InspectionFinding::Damaged,
            InspectionFinding::Missing,
            InspectionFinding::LiquidEvidence,
        ] {
            assert_eq!(
                InspectionFinding::from_str_exact(finding.as_str()).unwrap(),
                finding
            );
        }
        assert!(InspectionFinding::from_str_exact("good").is_err());
    }

    #[test]
    fn the_checklist_round_trips_through_json() {
        let value = checklist(&[("ports", "missing"), ("cameras", "intact")]);
        let text = serde_json::to_string(&value).expect("serialise");
        let parsed = PhysicalInspection::from_json(&text).expect("parse");
        assert_eq!(parsed, value);
        assert_eq!(
            parsed.finding(InspectionArea::Ports),
            InspectionFinding::Missing
        );
    }
}
