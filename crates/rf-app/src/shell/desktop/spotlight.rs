//! Cursor spotlight (flashlight) opacity math for desktop icons. Pure.
//!
//! All coordinates and radii are in logical GPUI pixels so the spotlight stays centred on the
//! pointer and keeps the same visual size across monitors and display scale factors.

/// Use the same falloff for drawing and for deciding when a mouse move needs a frame.
#[derive(Clone, Copy)]
struct Light {
    radius: f32,
    floor: f32,
}

impl Light {
    fn opacity(self, pointer: Option<(f32, f32)>, center: (f32, f32), fade: f32) -> f32 {
        let strength = alpha(pointer, center, self.radius * (90.0 / 220.0), self.radius, 0.0);
        self.floor + (1.0 - self.floor) * strength * fade
    }
}

/// Minimum rubber-band movement (in canvas pixels) before it counts as a marquee drag
/// and temporarily reveals all icons. Prevents a plain click or hold from flashing them.
pub(super) const BAND_REVEAL_THRESHOLD: i32 = 6;

/// Standard cubic smoothstep returning a value in `0.0..=1.0`.
pub(super) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if edge1 <= edge0 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Returns the centre of a tile rectangle in logical GPUI pixels.
pub(super) fn icon_center(x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    (x + w * 0.5, y + h * 0.5)
}

/// Computes the spotlight opacity multiplier for an icon whose centre is `center`.
/// When `pointer` is `None` (pointer outside the desktop surface), returns `min_alpha`.
pub(super) fn alpha(pointer: Option<(f32, f32)>, center: (f32, f32), inner_radius: f32, outer_radius: f32, min_alpha: f32) -> f32 {
    let min_a = min_alpha.clamp(0.0, 1.0);
    let Some((px, py)) = pointer else {
        return min_a;
    };
    let dx = px - center.0;
    let dy = py - center.1;
    // Only icons in the soft edge need the actual distance.
    let squared = dx * dx + dy * dy;
    if squared >= outer_radius * outer_radius {
        return min_a;
    }
    if squared <= inner_radius * inner_radius {
        return 1.0;
    }
    let fade = 1.0 - smoothstep(inner_radius, outer_radius, squared.sqrt());
    (min_a + (1.0 - min_a) * fade).clamp(0.0, 1.0)
}

/// Compare against the last painted frame so a move during the idle fade restores the icons.
#[derive(Default)]
pub(super) struct PaintedIcons {
    icons: Vec<((f32, f32), f32)>,
    probe: Option<usize>,
    light: Option<Light>,
}

impl PaintedIcons {
    pub(super) fn begin(&mut self, radius: u16, opacity: u16) {
        self.light = Some(Light { radius: f32::from(radius.clamp(60, 600)), floor: f32::from(opacity.min(100)) / 100.0 });
        self.icons.clear();
        self.probe = None;
    }

    pub(super) fn paint(&mut self, center: (f32, f32), pointer: Option<(f32, f32)>, fade: f32) -> f32 {
        let Some(light) = self.light else { return 1.0 };
        let opacity = light.opacity(pointer, center, fade);
        self.icons.push((center, opacity));
        if opacity > light.floor && (opacity < 1.0 || self.probe.is_none()) {
            self.probe = Some(self.icons.len() - 1);
        }
        opacity
    }

    pub(super) fn visible(&self) -> bool {
        self.probe.is_some()
    }

    pub(super) fn changes_at(&self, pos: (f32, f32)) -> bool {
        let Some(light) = self.light else { return false };
        if light.floor == 1.0 {
            return false;
        }
        // Test a fading icon first. A tiny move usually changes it, so most frames
        // need no scan of the other icons. Still check them if its opacity stayed put.
        if let Some(i) = self.probe {
            let (center, painted) = self.icons[i];
            if light.opacity(Some(pos), center, 1.0) != painted {
                return true;
            }
        }
        self.icons.iter().any(|&(center, painted)| {
            let dx = pos.0 - center.0;
            let dy = pos.1 - center.1;
            if dx * dx + dy * dy >= light.radius * light.radius {
                painted != light.floor
            } else {
                light.opacity(Some(pos), center, 1.0) != painted
            }
        })
    }
}

/// Returns the fade multiplier (`1.0` while active, smoothly easing to `0.0` during fade-out).
pub(super) fn idle_fade(elapsed_ms: f32, delay_ms: f32, fade_ms: f32) -> f32 {
    if elapsed_ms <= delay_ms {
        return 1.0;
    }
    if fade_ms <= 0.0 {
        return 0.0;
    }
    let after = elapsed_ms - delay_ms;
    if after >= fade_ms {
        return 0.0;
    }
    (1.0 - smoothstep(0.0, fade_ms, after)).clamp(0.0, 1.0)
}

/// Whether a rubber-band gesture has moved far enough to count as a marquee selection.
pub(super) fn band_dragging(start: (i32, i32), cur: (i32, i32)) -> bool {
    (cur.0 - start.0).abs() + (cur.1 - start.1).abs() > BAND_REVEAL_THRESHOLD
}

/// A context menu leaves the spotlight alone. Only direct manipulation needs every icon visible.
pub(super) fn revealed(band: bool, drag: bool, renaming: bool) -> bool {
    band || drag || renaming
}

/// Multiplies a tile's existing opacity (cut/drag/auto-hide) with the spotlight multiplier.
pub(super) fn compose_opacity(base: f32, spotlight: f32) -> f32 {
    (base * spotlight).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_repaint_when_pointer_motion_changes_an_icon() {
        let mut frame = PaintedIcons::default();
        frame.begin(220, 0);
        frame.paint((100.0, 100.0), Some((100.0, 100.0)), 0.0);
        frame.paint((100.0, 400.0), None, 0.0);
        assert!(!frame.visible());
        assert!((400..1400).all(|x| !frame.changes_at((x as f32, 100.0))));
        assert!(frame.changes_at((100.0, 400.0)));
        frame.begin(220, 0);
        frame.paint((100.0, 100.0), Some((100.0, 100.0)), 1.0);
        assert!(frame.visible());
        assert!(!frame.changes_at((120.0, 100.0)));
        assert!(frame.changes_at((250.0, 100.0)));
        assert!(frame.changes_at((500.0, 100.0)));
        frame.begin(220, 0);
        frame.paint((100.0, 100.0), Some((100.0, 100.0)), 0.5);
        assert!(frame.changes_at((120.0, 100.0)));
        frame.begin(220, 0);
        assert!(!frame.visible());
        assert!(!frame.changes_at((100.0, 100.0)));
    }

    #[test]
    fn an_unchanged_edge_icon_does_not_hide_changes_elsewhere() {
        let mut frame = PaintedIcons::default();
        frame.begin(220, 0);
        frame.paint((0.0, 300.0), Some((0.0, -150.0)), 1.0);
        frame.paint((0.0, 0.0), Some((0.0, -150.0)), 1.0);
        assert!(!frame.changes_at((0.0, -150.0)));
        assert!(frame.changes_at((0.0, 150.0)));
        frame.begin(220, 0);
        assert!(!frame.visible());
        assert!(!frame.changes_at((0.0, 150.0)));
    }

    #[test]
    fn custom_radius_and_idle_opacity_agree_with_repaint_decisions() {
        let mut frame = PaintedIcons::default();
        let center = (0.0, 0.0);
        frame.begin(400, 30);
        assert_eq!(frame.paint(center, None, 0.0), 0.3);
        assert!(!frame.visible());
        assert!(!frame.changes_at((401.0, 0.0)));
        assert!(frame.changes_at((300.0, 0.0)));
        assert!((frame.paint(center, Some(center), 0.5) - 0.65).abs() < 0.001);
        frame.begin(60, 100);
        assert_eq!(frame.paint(center, None, 0.0), 1.0);
        assert!(!frame.changes_at(center));
    }

    #[test]
    fn smoothstep_endpoints_and_midpoint() {
        assert_eq!(smoothstep(10.0, 20.0, 5.0), 0.0);
        assert_eq!(smoothstep(10.0, 20.0, 10.0), 0.0);
        assert!((smoothstep(10.0, 20.0, 15.0) - 0.5).abs() < 1e-6);
        assert_eq!(smoothstep(10.0, 20.0, 20.0), 1.0);
        assert_eq!(smoothstep(10.0, 20.0, 30.0), 1.0);
        // degenerate range does not divide by zero or NaN
        assert_eq!(smoothstep(10.0, 10.0, 10.0), 1.0);
        assert_eq!(smoothstep(10.0, 10.0, 9.0), 0.0);
    }

    #[test]
    fn alpha_is_full_inside_smooth_in_between_and_min_outside() {
        let p = Some((100.0, 100.0));
        assert_eq!(alpha(p, (100.0, 100.0), 90.0, 220.0, 0.0), 1.0);
        assert_eq!(alpha(p, (190.0, 100.0), 90.0, 220.0, 0.0), 1.0);
        assert_eq!(alpha(p, (320.0, 100.0), 90.0, 220.0, 0.0), 0.0);
        assert_eq!(alpha(p, (400.0, 100.0), 90.0, 220.0, 0.1), 0.1);
        assert_eq!(alpha(None, (100.0, 100.0), 90.0, 220.0, 0.0), 0.0);
        assert_eq!(alpha(None, (100.0, 100.0), 90.0, 220.0, 0.15), 0.15);

        let mid = alpha(p, (255.0, 100.0), 90.0, 220.0, 0.0);
        assert!((mid - 0.5).abs() < 1e-5, "expected ~0.5 at midpoint, got {mid}");

        let values: Vec<f32> = (0..=10)
            .map(|i| alpha(p, (190.0 + i as f32 * 13.0, 100.0), 90.0, 220.0, 0.0))
            .collect();
        assert!(values.windows(2).all(|w| w[0] >= w[1]), "must fade monotonically: {values:?}");
    }

    #[test]
    fn icon_center_uses_half_dimensions() {
        assert_eq!(icon_center(10.0, 20.0, 80.0, 60.0), (50.0, 50.0));
    }

    #[test]
    fn idle_fade_holds_then_smoothly_reaches_zero() {
        assert_eq!(idle_fade(0.0, 1500.0, 450.0), 1.0);
        assert_eq!(idle_fade(1500.0, 1500.0, 450.0), 1.0);
        let mid = idle_fade(1725.0, 1500.0, 450.0);
        assert!((mid - 0.5).abs() < 1e-5, "expected ~0.5 at midpoint, got {mid}");
        assert_eq!(idle_fade(1950.0, 1500.0, 450.0), 0.0);
        assert_eq!(idle_fade(3000.0, 1500.0, 450.0), 0.0);
        assert_eq!(idle_fade(1501.0, 1500.0, 0.0), 0.0);
    }

    #[test]
    fn band_dragging_ignores_clicks_and_tiny_jitter() {
        assert!(!band_dragging((100, 100), (100, 100)));
        assert!(!band_dragging((100, 100), (103, 102)));
        assert!(band_dragging((100, 100), (104, 103)));
    }

    #[test]
    fn revealed_and_compose_opacity() {
        assert!(!revealed(false, false, false));
        assert!(revealed(true, false, false));
        assert!(revealed(false, true, false));
        assert!(revealed(false, false, true));

        assert!((compose_opacity(0.6, 0.5) - 0.3).abs() < 1e-6);
        assert_eq!(compose_opacity(0.5, 0.0), 0.0);
        assert_eq!(compose_opacity(1.5, 1.0), 1.0);
    }
}
