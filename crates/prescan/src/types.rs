use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileKind {
    Prod,
    Test,
    Generated,
    Config,
    Deploy,
    Migration,
    Spec,
    Other,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScanEffort {
    #[default]
    #[serde(alias = "quick")]
    Minimal,
    #[serde(alias = "standard")]
    Medium,
    #[serde(alias = "deep")]
    Maximum,
}

impl ScanEffort {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "standard" | "std" | "medium" | "med" => Self::Medium,
            "deep" | "maximum" | "max" => Self::Maximum,
            _ => Self::Minimal,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Medium => "medium",
            Self::Maximum => "maximum",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Minimal => "quick",
            Self::Medium => "standard",
            Self::Maximum => "deep",
        }
    }

    pub fn multiplier(self) -> f64 {
        match self {
            Self::Minimal => 1.0,
            Self::Medium => 3.0,
            Self::Maximum => 5.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct EffortEstimates {
    pub minimal: f64,
    pub medium: f64,
    pub maximum: f64,
    pub maximum_with_map: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DepTier {
    Light,
    Medium,
    Heavy,
}

impl DepTier {
    pub fn mock_credits(self) -> f64 {
        match self {
            Self::Light => 3.0,
            Self::Medium => 8.0,
            Self::Heavy => 20.0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light Mock",
            Self::Medium => "Medium Mock",
            Self::Heavy => "Heavy Mock",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedDep {
    pub id: String,
    pub name: String,
    pub category: String,
    pub tier: DepTier,
    pub mock_credits: f64,
    pub evidence: Vec<String>,
    pub optional: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanguageStat {
    pub language: String,
    pub files: usize,
    pub prod_loc: usize,
    pub share_pct: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeaserFinding {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub file: String,
    pub start_line: usize,
    pub end_line: usize,
    pub confidence_pct: u8,
    pub summary: String,
    pub proof: Vec<String>,
    pub snippet: String,
    pub deletion_diff: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanQuote {
    pub prod_loc: usize,
    pub effort: ScanEffort,
    pub include_map: bool,
    pub map_addon_credits: f64,
    pub effort_multiplier: f64,
    pub effort_estimates: EffortEstimates,
    pub base_loc_credits: f64,
    pub mock_deps_credits: f64,
    pub raw_total_credits: f64,
    pub estimated_credits: f64,
    pub estimated_usd: f64,
    pub is_free_scan: bool,
    pub is_incremental: bool,
    pub complexity_profile: String,
    pub active_mock_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrescanReport {
    pub total_files: usize,
    pub indexable_files: usize,
    pub prod_files: usize,
    pub total_loc: usize,
    pub prod_loc: usize,
    pub languages: Vec<LanguageStat>,
    pub detected_deps: Vec<DetectedDep>,
    pub bloat_score: u8,
    pub teaser_findings: Vec<TeaserFinding>,
    pub quote: ScanQuote,
}

pub struct ScannedFile {
    pub rel_path: String,
    pub language: String,
    pub kind: FileKind,
    pub total_loc: usize,
    pub prod_loc: usize,
    pub content: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_supports_both_tier_names_and_legacy_aliases() {
        assert_eq!(ScanEffort::parse("quick"), ScanEffort::Minimal);
        assert_eq!(ScanEffort::parse("minimal"), ScanEffort::Minimal);
        assert_eq!(ScanEffort::parse("standard"), ScanEffort::Medium);
        assert_eq!(ScanEffort::parse("medium"), ScanEffort::Medium);
        assert_eq!(ScanEffort::parse("deep"), ScanEffort::Maximum);
        assert_eq!(ScanEffort::parse("maximum"), ScanEffort::Maximum);
        assert_eq!(ScanEffort::Minimal.display_label(), "quick");
        assert_eq!(ScanEffort::Medium.display_label(), "standard");
        assert_eq!(ScanEffort::Maximum.display_label(), "deep");
    }

    #[test]
    fn serde_accepts_new_and_wire_names() {
        let q: ScanEffort = serde_json::from_str("\"quick\"").unwrap();
        let s: ScanEffort = serde_json::from_str("\"standard\"").unwrap();
        let d: ScanEffort = serde_json::from_str("\"deep\"").unwrap();
        assert_eq!(q, ScanEffort::Minimal);
        assert_eq!(s, ScanEffort::Medium);
        assert_eq!(d, ScanEffort::Maximum);
        assert_eq!(serde_json::to_string(&d).unwrap(), "\"maximum\"");
    }
}
