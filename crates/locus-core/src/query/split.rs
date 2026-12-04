//! Editor / results split of a query pane: the editor gets 35 % of the space by default so the
//! results grid gets the larger share,
//! dragged the divider to (`settings.json`, `editor_split`).

/// Share of the pane height the editor gets by default.
pub const EDITOR_SHARE: f32 = 0.35;
/// Smallest default editor height in px.
pub const EDITOR_MIN: f32 = 120.0;
/// Bounds of a remembered share: the editor and the results each keep at least this much.
pub const SHARE_MIN: f32 = 0.15;
pub const SHARE_MAX: f32 = 0.85;

/// Default editor height for a pane that is `pane_h` px high.
pub fn default_editor_height(pane_h: f32) -> f32 {
    editor_height(pane_h, None)
}

/// A remembered share forced into `SHARE_MIN..=SHARE_MAX`; junk (NaN, infinite) is dropped.
pub fn clamp_share(share: f32) -> Option<f32> {
    share.is_finite().then(|| share.clamp(SHARE_MIN, SHARE_MAX))
}

/// Editor height for a pane `pane_h` px high: the remembered `share` (clamped) or
/// `EDITOR_SHARE`, never above the pane minus a 120 px results strip, never below `EDITOR_MIN`.
pub fn editor_height(pane_h: f32, share: Option<f32>) -> f32 {
    let share = share.and_then(clamp_share).unwrap_or(EDITOR_SHARE);
    (pane_h * share).min(pane_h - 120.0).max(EDITOR_MIN)
}

/// The share to remember after a drag left the editor `editor_px` of a `container_px` pane.
pub fn share_of(editor_px: f32, container_px: f32) -> Option<f32> {
    if container_px.is_nan() || container_px <= 0.0 {
        return None;
    }
    clamp_share(editor_px / container_px)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_share() {
        assert_eq!(default_editor_height(600.0), 210.0);
    }

    #[test]
    fn small_pane_keeps_a_results_strip_and_a_minimum() {
        assert_eq!(default_editor_height(200.0), EDITOR_MIN);
        assert_eq!(default_editor_height(0.0), EDITOR_MIN);
    }

    #[test]
    fn remembered_share_is_used_and_clamped() {
        assert_eq!(editor_height(1000.0, Some(0.5)), 500.0);
        assert_eq!(editor_height(1000.0, Some(0.99)), 850.0);
        assert_eq!(editor_height(1000.0, Some(0.0)), 150.0);
        assert_eq!(editor_height(1000.0, Some(f32::NAN)), 350.0);
    }

    #[test]
    fn share_of_a_drag() {
        assert_eq!(share_of(300.0, 600.0), Some(0.5));
        assert_eq!(share_of(590.0, 600.0), Some(SHARE_MAX));
        assert_eq!(share_of(1.0, 600.0), Some(SHARE_MIN));
        assert_eq!(share_of(100.0, 0.0), None);
        assert_eq!(share_of(f32::NAN, 600.0), None);
    }
}
