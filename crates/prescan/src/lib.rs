pub mod binary_filter;
pub mod deps;
pub mod loc;
pub mod pricing;
pub mod secrets;
pub mod teaser;
pub mod types;
pub mod upload;
pub mod walker;

use anyhow::Result;
use std::path::{Path, PathBuf};
pub use secrets::SecretFinding;
pub use types::{
    DepTier, DetectedDep, EffortEstimates, FileKind, LanguageStat, PrescanReport, ScanEffort,
    ScanQuote, TeaserFinding,
};
pub use upload::{UploadFileEntry, UploadFilterOptions, UploadPlan, UploadSourceMode};

pub fn analyze_directory(
    root: &Path,
    disabled_dep_ids: &[String],
    is_incremental: bool,
) -> Result<PrescanReport> {
    let _ = disabled_dep_ids;
    analyze_directory_with_effort(root, ScanEffort::Minimal, is_incremental)
}

pub fn analyze_directory_with_effort(
    root: &Path,
    effort: ScanEffort,
    is_incremental: bool,
) -> Result<PrescanReport> {
    analyze_directory_with_options(root, effort, false, is_incremental)
}

pub fn analyze_directory_with_options(
    root: &Path,
    effort: ScanEffort,
    include_map: bool,
    is_incremental: bool,
) -> Result<PrescanReport> {
    analyze_directory_with_rate(
        root,
        effort,
        include_map,
        is_incremental,
        pricing::CREDITS_PER_1K_LOC,
    )
}

pub fn analyze_directory_with_rate(
    root: &Path,
    effort: ScanEffort,
    include_map: bool,
    is_incremental: bool,
    credits_per_1k_loc: f64,
) -> Result<PrescanReport> {
    let collected = walker::collect_indexable_files(root)?;
    Ok(analyze_paths_with_rate(
        root,
        &collected.paths,
        effort,
        include_map,
        is_incremental,
        credits_per_1k_loc,
    ))
}

pub fn analyze_paths_with_options(
    root: &Path,
    paths: &[PathBuf],
    effort: ScanEffort,
    include_map: bool,
    is_incremental: bool,
) -> PrescanReport {
    analyze_paths_with_rate(
        root,
        paths,
        effort,
        include_map,
        is_incremental,
        pricing::CREDITS_PER_1K_LOC,
    )
}

pub fn analyze_paths_with_rate(
    root: &Path,
    paths: &[PathBuf],
    effort: ScanEffort,
    include_map: bool,
    is_incremental: bool,
    credits_per_1k_loc: f64,
) -> PrescanReport {
    let scanned = loc::scan_files(root, paths);
    let prod_files = scanned.iter().filter(|f| f.kind == FileKind::Prod).count();
    let total_loc: usize = scanned.iter().map(|f| f.total_loc).sum();
    let prod_loc: usize = scanned.iter().map(|f| f.prod_loc).sum();
    let languages = loc::summarize_languages(&scanned);
    let quote = pricing::calculate_quote_with_rate(
        prod_loc,
        effort,
        include_map,
        is_incremental,
        credits_per_1k_loc,
    );

    PrescanReport {
        total_files: scanned.len(),
        indexable_files: paths.len(),
        prod_files,
        total_loc,
        prod_loc,
        languages,
        detected_deps: Vec::new(),
        bloat_score: 0,
        teaser_findings: Vec::new(),
        quote,
    }
}
