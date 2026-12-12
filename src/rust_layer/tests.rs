//! Transport-independent contracts for the rust-glass paint adapter.
use super::*;

#[test]
fn no_remap_adjusts_geometry_not_backdrop_or_shading() {
    for original in [
        Material::LENS,
        Material::REGULAR,
        Material::THICK,
        Material::BLOB,
    ] {
        let test = geometry(original, false);
        assert_eq!(geometry(original, true), original);
        assert_eq!(test.blur, original.blur);
        assert_eq!(test.rim, original.rim);
        assert_eq!(test.tint, original.tint);
        assert_eq!(
            (
                test.refraction,
                test.outer_refraction,
                test.pinch,
                test.magnify
            ),
            (0., 0., 0., 1.)
        );
    }
}
#[test]
fn only_app_owned_opaque_scene_becomes_rgba() {
    let v = upload(&[0xff112233, 0xfffe8812]);
    assert_eq!(v.as_slice(), &[17, 34, 51, 255, 254, 136, 18, 255]);
}
#[test]
fn buttons_are_paint_intents_not_additional_actions() {
    let mut cv = crate::canvas::Canvas::new().unwrap();
    cv.begin(1220, 700, 1., 0xfafafa);
    cv.start_workspace(true);
    cv.glass[21] = 2.;
    cv.glass[23] = 1.;
    cv.glass[4] = 0.7;
    let r = crate::canvas::Rect::new(570., 377., 151., 34.);
    assert!(cv.mirror(Control::Button { r, primary: false }));
    assert_eq!(cv.mirrors.len(), 1);
    assert!(cv.controls.is_empty());
    cv.begin(1220, 700, 1., 0xfafafa);
    assert!(cv.mirrors.is_empty());
    cv.start_workspace(true);
    cv.glass[21] = 2.;
    cv.glass[23] = 0.;
    cv.glass[4] = 1.;
    assert!(cv.mirror(Control::Button { r, primary: false }));
    cv.rg_blocked = true;
    assert!(cv.mirror(Control::Button { r, primary: false }));
    cv.in_popup = true;
    assert!(!cv.mirror(Control::Button { r, primary: false }));
    cv.in_popup = false;
    cv.glass[4] = 0.;
    assert!(!cv.mirror(Control::Button { r, primary: false }));
    cv.glass[23] = 1.;
    cv.glass[4] = 1.;
    cv.glass[18] = 1.;
    assert!(!cv.mirror(Control::Button { r, primary: false }));
}
