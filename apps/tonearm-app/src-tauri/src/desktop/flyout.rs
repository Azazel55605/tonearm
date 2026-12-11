use tauri::{PhysicalPosition, PhysicalRect, PhysicalSize};

/// All geometry is in physical pixels on the monitor that owns the tray icon.
pub(super) fn origin(
    area: &PhysicalRect<i32, u32>,
    icon: Option<PhysicalRect<i32, u32>>,
    size: PhysicalSize<i32>,
    gap: i32,
) -> PhysicalPosition<i32> {
    let left = area.position.x;
    let top = area.position.y;
    let right = left.saturating_add_unsigned(area.size.width);
    let bottom = top.saturating_add_unsigned(area.size.height);
    let max_x = right.saturating_sub(size.width).max(left);
    let max_y = bottom.saturating_sub(size.height).max(top);
    let Some(icon) = icon else {
        return PhysicalPosition::new(
            max_x.saturating_sub(gap).max(left),
            max_y.saturating_sub(gap).max(top),
        );
    };
    let center = icon.position.x.saturating_add_unsigned(icon.size.width / 2);
    let y = if icon.position.y.abs_diff(top) < icon.position.y.abs_diff(bottom) {
        icon.position
            .y
            .saturating_add_unsigned(icon.size.height)
            .saturating_add(gap)
    } else {
        icon.position
            .y
            .saturating_sub(size.height)
            .saturating_sub(gap)
    };
    PhysicalPosition::new(
        center.saturating_sub(size.width / 2).clamp(left, max_x),
        y.clamp(top, max_y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: u32, h: u32) -> PhysicalRect<i32, u32> {
        PhysicalRect {
            position: (x, y).into(),
            size: (w, h).into(),
        }
    }

    #[test]
    fn fits_above_or_below_the_icon_on_its_own_monitor() {
        let panel = (360, 240).into();
        let bottom = origin(
            &rect(0, 0, 1920, 1040),
            Some(rect(1890, 1040, 24, 24)),
            panel,
            8,
        );
        assert_eq!(bottom, (1560, 792).into());
        let top = origin(
            &rect(-1920, 40, 1920, 1040),
            Some(rect(-400, 8, 24, 24)),
            panel,
            8,
        );
        assert_eq!(top, (-568, 40).into());
    }

    #[test]
    fn hidden_icon_and_oversized_panels_stay_on_screen() {
        let area = rect(-1280, -120, 1280, 700);
        assert_eq!(
            origin(&area, None, (450, 300).into(), 10),
            (-460, 270).into()
        );
        assert_eq!(origin(&area, None, (1500, 1200).into(), 10), area.position);
    }
}
