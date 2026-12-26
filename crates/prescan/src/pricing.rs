use crate::types::{DetectedDep, EffortEstimates, ScanEffort, ScanQuote};

pub const FREE_TIER_MAX_LOC: usize = 20_000;
pub const MIN_PAID_LOC_CREDITS: f64 = 4.0;
pub const CREDITS_PER_1K_LOC: f64 = 0.38;
pub const MIN_CREDITS_PER_1K_LOC: f64 = 0.05;
pub const MAX_CREDITS_PER_1K_LOC: f64 = 50.0;
pub const INCREMENTAL_MULTIPLIER: f64 = 0.20;
pub const MAP_ADDON_RATIO: f64 = 1.50;

pub fn calculate_quote(
    prod_loc: usize,
    _detected_deps: &[DetectedDep],
    _disabled_dep_ids: &[String],
    is_incremental: bool,
) -> ScanQuote {
    calculate_quote_with_options(prod_loc, ScanEffort::Minimal, false, is_incremental)
}

pub fn calculate_quote_with_effort(
    prod_loc: usize,
    effort: ScanEffort,
    is_incremental: bool,
) -> ScanQuote {
    calculate_quote_with_options(prod_loc, effort, false, is_incremental)
}

pub fn calculate_quote_with_options(
    prod_loc: usize,
    effort: ScanEffort,
    include_map: bool,
    is_incremental: bool,
) -> ScanQuote {
    calculate_quote_with_rate(
        prod_loc,
        effort,
        include_map,
        is_incremental,
        CREDITS_PER_1K_LOC,
    )
}

pub fn calculate_quote_with_rate(
    prod_loc: usize,
    effort: ScanEffort,
    include_map: bool,
    is_incremental: bool,
    credits_per_1k_loc: f64,
) -> ScanQuote {
    let rate = if credits_per_1k_loc.is_finite() && credits_per_1k_loc > 0.0 {
        credits_per_1k_loc
    } else {
        CREDITS_PER_1K_LOC
    };
    let include_map = include_map && effort == ScanEffort::Maximum;
    let effective_mult = if include_map {
        effort.multiplier() * (1.0 + MAP_ADDON_RATIO)
    } else {
        effort.multiplier()
    };

    if prod_loc == 0 {
        return ScanQuote {
            prod_loc: 0,
            effort,
            include_map,
            map_addon_credits: 0.0,
            effort_multiplier: effective_mult,
            effort_estimates: EffortEstimates {
                minimal: 0.0,
                medium: 0.0,
                maximum: 0.0,
                maximum_with_map: 0.0,
            },
            base_loc_credits: 0.0,
            mock_deps_credits: 0.0,
            raw_total_credits: 0.0,
            estimated_credits: 0.0,
            estimated_usd: 0.0,
            is_free_scan: effort == ScanEffort::Minimal && !is_incremental,
            is_incremental,
            complexity_profile: "Small".into(),
            active_mock_count: 0,
        };
    }

    // Conservative lower-bound LOC base.
    let raw_minimal = ((prod_loc as f64 / 1000.0) * rate)
        .floor()
        .max(MIN_PAID_LOC_CREDITS);

    let minimal_paid = if is_incremental {
        round2((raw_minimal * INCREMENTAL_MULTIPLIER).floor().max(3.0))
    } else {
        round2(raw_minimal)
    };

    let minimal_free = !is_incremental && prod_loc <= FREE_TIER_MAX_LOC;
    let maximum_base = round2(minimal_paid * ScanEffort::Maximum.multiplier());
    let map_addon_full = round2(maximum_base * MAP_ADDON_RATIO);

    let effort_estimates = EffortEstimates {
        minimal: if minimal_free { 0.0 } else { minimal_paid },
        medium: round2(minimal_paid * ScanEffort::Medium.multiplier()),
        maximum: maximum_base,
        maximum_with_map: round2(maximum_base + map_addon_full),
    };

    let map_addon_credits = if include_map { map_addon_full } else { 0.0 };
    let estimated_credits = match effort {
        ScanEffort::Minimal => effort_estimates.minimal,
        ScanEffort::Medium => effort_estimates.medium,
        ScanEffort::Maximum => {
            if include_map {
                effort_estimates.maximum_with_map
            } else {
                effort_estimates.maximum
            }
        }
    };

    let is_free_scan = minimal_free && effort == ScanEffort::Minimal;

    let complexity_profile = if prod_loc >= 300_000 {
        "Large".into()
    } else if prod_loc >= 75_000 {
        "Medium".into()
    } else {
        "Small".into()
    };

    ScanQuote {
        prod_loc,
        effort,
        include_map,
        map_addon_credits,
        effort_multiplier: effective_mult,
        effort_estimates,
        base_loc_credits: round2(estimated_credits - map_addon_credits),
        mock_deps_credits: map_addon_credits,
        raw_total_credits: estimated_credits,
        estimated_credits,
        estimated_usd: estimated_credits,
        is_free_scan,
        is_incremental,
        complexity_profile,
        active_mock_count: usize::from(include_map),
    }
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_tier_applies_up_to_20k_quick_only() {
        let at_cap = calculate_quote_with_options(20_000, ScanEffort::Minimal, false, false);
        assert!(at_cap.is_free_scan);
        assert_eq!(at_cap.estimated_credits, 0.0);

        let over_cap = calculate_quote_with_options(20_001, ScanEffort::Minimal, false, false);
        assert!(!over_cap.is_free_scan);
        assert!(over_cap.estimated_credits >= MIN_PAID_LOC_CREDITS);

        let standard_small = calculate_quote_with_options(10_000, ScanEffort::Medium, false, false);
        assert!(!standard_small.is_free_scan);
        assert_eq!(standard_small.estimated_credits, 12.0);
    }

    #[test]
    fn incremental_rescan_uses_twenty_percent_multiplier() {
        let full = calculate_quote_with_options(200_000, ScanEffort::Minimal, false, false);
        let inc = calculate_quote_with_options(200_000, ScanEffort::Minimal, false, true);
        assert!(!inc.is_free_scan);
        assert_eq!(full.estimated_credits, 76.0);
        assert_eq!(inc.estimated_credits, 15.0);

        let tiny_inc = calculate_quote_with_options(5_000, ScanEffort::Minimal, false, true);
        assert_eq!(tiny_inc.estimated_credits, 3.0);
    }

    #[test]
    fn deep_map_addon_scales_only_on_maximum() {
        let deep = calculate_quote_with_options(100_000, ScanEffort::Maximum, false, false);
        let deep_map = calculate_quote_with_options(100_000, ScanEffort::Maximum, true, false);
        assert_eq!(deep.estimated_credits, 190.0);
        assert_eq!(deep_map.estimated_credits, 475.0);
        assert!(deep_map.include_map);

        let ignored_map = calculate_quote_with_options(100_000, ScanEffort::Medium, true, false);
        assert!(!ignored_map.include_map);
        assert_eq!(ignored_map.map_addon_credits, 0.0);
    }

    #[test]
    fn zero_loc_and_invalid_rate_behave_safely() {
        let zero = calculate_quote_with_options(0, ScanEffort::Minimal, false, false);
        assert_eq!(zero.estimated_credits, 0.0);
        assert!(zero.is_free_scan);

        let fallback = calculate_quote_with_rate(100_000, ScanEffort::Minimal, false, false, -5.0);
        assert_eq!(fallback.estimated_credits, 38.0);
    }
}
