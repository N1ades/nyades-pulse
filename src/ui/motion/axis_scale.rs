//! Stable display geometry. Never changes the decoded sensor values.
pub(super) const AXIS_SPAN: i16 = 2048;

pub(super) fn axis_offset(raw: i16) -> f32 {
    280. * f32::from(raw.clamp(-AXIS_SPAN, AXIS_SPAN)) / f32::from(AXIS_SPAN)
}

pub(super) fn axis_label(raw: i16) -> String {
    if raw.unsigned_abs() > AXIS_SPAN as u16 {
        format!("{raw}*")
    } else {
        raw.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_data_change_does_not_move_another_axis() {
        let a = [256, 1024, -7];
        let b = [256, 1025, -7];
        assert_eq!(axis_offset(a[0]), axis_offset(b[0]));
        assert_eq!(axis_offset(a[2]), axis_offset(b[2]));
        assert!((axis_offset(b[1])-axis_offset(a[1])).abs() < 0.2);
    }
    #[test]
    fn out_of_range_is_a_bounded_bar_not_a_rewritten_value() {
        assert_eq!(AXIS_SPAN,2048);
        assert_eq!(axis_label(2048), "2048");
        assert_eq!(axis_label(2049), "2049*");
        assert_eq!(axis_label(i16::MIN), "-32768*");
        assert_eq!(axis_offset(i16::MIN),-280.);
        assert_eq!(axis_offset(i16::MAX),280.);
    }
}