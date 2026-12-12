# A useful control surface, not a glass filter

## Decide what should bend

Use a raised, coherent navigation and toolbar layer over meaningful app content. A live inspection lens can magnify a reading; text, values, focus and hit regions remain stable above it. Keep dense settings on quiet surfaces. Do not put an independent shiny panel around every field. Choose the active control from its state, not the brightest background patch. Use one focal accent and an additional shape, label or icon for status.

| Layer | Technique | Evidence |
| --- | --- | --- |
| App scene | Actual generated chart, artwork or UI underlay → optical pass → foreground ink. Include real visual variation under edges without duplicating interactive data. | Compare the app's own render targets. |
| Windows host | [HostBackdropBrush](https://learn.microsoft.com/en-us/uwp/api/windows.ui.composition.compositor.createhostbackdropbrush) is a compositor input, not a texture returned to the app. A filtered or segmented affine band is an approximation. | Factory success is not a measured bend. No screen/window capture or readback. Without separate lawful evidence, mark the visible external effect unverified. |
| Fallback | Opaque fill, separator and selected marker with the same geometry and interaction. | Exercise unsupported effects, lost device, inactive window and Reduce Transparency. |

## Keep the two optical models distinct

**Stock rust-glass 0.4.0.** [Material](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/material.rs) controls in points drive the [WGSL lens](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/gpu/glass.wgsl). Start with `Material::REGULAR` for navigation and `Material::LENS` for the data reader. Tune depth, refraction, outer refraction, pinch and dispersion against a line that crosses the shoulder. Adjust blur/tint only after the bend is clear. The shader uses a designed displacement profile; it is not proof of two physical interfaces. To isolate lens displacement, keep blur, tint, shape, clipping and ink constant and disable refraction, outer refraction, pinch and dispersion with magnification at one. Verify the actual shader path, including any remaining adaptive filtering.

[Crate colors](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/color.rs) are straight sRGB, blended in that encoding. Its Headless target is `Rgba8Unorm`. When importing premultiplied BGRA, verify the source convention: reorder channels, guard zero alpha, unpremultiply as needed or composite on the intended base before making an opaque image. Swapping channels and forcing alpha to 255 works only for known opaque input. Avoid double gamma conversion. Verify with a partially transparent colored edge and both light and dark backings.

**Custom optical pass only.** If the project claims a two-interface physical model, trace through the actual profile, not the stock material values. In DIP with +z toward the viewer: for thickness h, `N = normalize(-∂xh, -∂yh, 1)` and incident I facing −z, trace `T = refract(I,N,1/n)` then `E = refract(T,+Z,n)` at a flat exit. Sample the scene at `P + h*T.xy/(-T.z) + gap*E.xy/(-E.z)`, accounting for the unbent baseline at oblique incidence. Convert to normalized texture coordinates once. Guard grazing denominators and total internal reflection; never sample a zero ray. Use [dielectric Fresnel](https://www.pbr-book.org/4ed/Reflection_Models/Specular_Reflection_and_Transmission) per interface: direct transmission weight `(1-F1)(1-F2)`, remaining weight to reflected environment for a single-pass approximation. Blend this pass in linear light and encode at its boundary. Test unit index, symmetric edges, off-axis rays and uniform light. Wavelength indices and curve widths are design choices, not Apple values.

## Motion and gates

Use a stable ID for [spring state](https://github.com/MasterKPG/rust-glass/blob/92ca11a5902f4804cac4dda4d287b0f44c18914d/crates/rust-glass/src/animation.rs). Retarget from current position and velocity, using elapsed seconds, not increments per frame. Interrupt a direction change without jumping or moving a hitbox. Stop repainting at rest. Reduce Motion snaps to the target, preserving feedback; Reduce Transparency bypasses refraction **and** host translucency, not merely a stronger tint. Test separately and together. On loss of focus reduce highlights without hiding state.

Local acceptance targets, not Apple specifications:

- Matched on/off frames, identical synthetic scene and scale. On a calibrated line pattern compare the location of extrema, not just RGB difference: opposite edges should deflect in opposite directions within the main bevel. Blur alone changes spread. Check both the diagnostic grid and the real trend.
- No glyph or focus geometry drift; at most one physical pixel of contour raster error at 100/125/150%. Compare a frozen frame after turning off motion and after resizing. With transparency reduced, switching the generated backing black↔white should change opaque client colors by at most 1/255.
- On actual composites target ≥4.5:1 for normal text and ≥3:1 for meaningful control boundaries. Measure relative luminance from decoded sRGB for representative foreground/background pairs, not from antialiased edge pixels. Report worst-case state and unresolved live backdrop risk. Use a protective fill if the content cannot guarantee legibility.

Apple references: [Materials](https://developer.apple.com/design/human-interface-guidelines/materials), [Motion](https://developer.apple.com/design/human-interface-guidelines/motion), [Charts](https://developer.apple.com/design/human-interface-guidelines/charts), [Meet](https://developer.apple.com/videos/play/wwdc2025/219/), [Design](https://developer.apple.com/videos/play/wwdc2025/356/), [Build](https://developer.apple.com/videos/play/wwdc2025/323/).
