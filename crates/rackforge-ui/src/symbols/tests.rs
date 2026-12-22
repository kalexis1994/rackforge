use super::*;
use OpticalSize::*;

const SQUARE: &str = r#"<svg viewBox="0 0 24 24"><path d="M0 0H24V24H0Z"/></svg>"#;
const TRIANGLE: &str = r#"<svg viewBox="0 0 24 24"><path d="M0 0L24 12L0 24Z"/></svg>"#;

#[test]
fn optical_boundaries_use_the_actual_edge() {
    let symbol = VectorSymbol::from_svg(SymbolSources {
        small: Some(SQUARE),
        medium: Some(TRIANGLE),
        large: Some(SQUARE),
    })
    .unwrap();
    for (edge, expected) in [
        (10, Small),
        (23, Small),
        (24, Medium),
        (47, Medium),
        (48, Large),
        (512, Large),
    ] {
        let mask = symbol.rasterize(edge).unwrap();
        assert_eq!(mask.variant, expected);
        assert_eq!(mask.coverage().len(), edge * edge);
        assert_eq!(
            mask.coverage()[edge - 1],
            if expected == Medium { 0 } else { 255 }
        );
    }
    assert!(symbol.rasterize(0).is_none());
    assert!(symbol.rasterize(1025).is_none());
}

#[test]
fn partial_sets_prefer_the_nearest_drawing_then_the_simpler_one() {
    for (available, expected) in [
        ([true, false, true], [Small, Small, Large]),
        ([false, true, true], [Medium, Medium, Large]),
        ([true, true, false], [Small, Medium, Medium]),
        ([false, false, true], [Large; 3]),
        ([false, true, false], [Medium; 3]),
        ([true, false, false], [Small; 3]),
    ] {
        let [small, medium, large] = available.map(|present| present.then_some(TRIANGLE));
        let symbol = VectorSymbol::from_svg(SymbolSources {
            small,
            medium,
            large,
        })
        .unwrap();
        assert_eq!(
            [20, 32, 64].map(|edge| symbol.rasterize(edge).unwrap().variant),
            expected
        );
    }
    let generic = VectorSymbol::from_svg(SymbolSources::default()).unwrap();
    let plug = generic.rasterize(20).unwrap();
    assert!(plug.coverage().contains(&0) && plug.coverage().contains(&255));
}

#[test]
fn masks_are_reused_across_frames_and_evicted_by_recency() {
    let symbol = VectorSymbol::from_svg(SymbolSources::default()).unwrap();
    let first = symbol.rasterize(16).unwrap();
    let second = symbol.rasterize(20).unwrap();
    for edge in [24, 48, 16, 64] {
        symbol.rasterize(edge).unwrap();
    }
    let rerendered = symbol.rasterize(16).unwrap();
    assert!(std::ptr::eq(first.coverage(), rerendered.coverage()));
    assert!(!std::ptr::eq(
        second.coverage(),
        symbol.rasterize(20).unwrap().coverage()
    ));
}

#[test]
fn drawings_accept_only_bounded_geometry() {
    for unsupported in [
        r#"<svg viewBox="0 0 24 0"><path d="M0 0H1V1Z"/></svg>"#,
        r#"<svg viewBox="0 0 24 24"><image href="test.png"/></svg>"#,
        r#"<svg viewBox="0 0 24 24"><path d="?" /></svg>"#,
        r#"<svg viewBox="0 0 24 24"><path d="M0 0H5V5Z" fill="red"/></svg>"#,
        r#"<svg viewBox="0 0 24 24"><script/></svg>"#,
    ] {
        assert!(Geometry::parse(unsupported).is_err());
    }
    let many = SQUARE.replace("H24", &"H24".repeat(2049));
    assert!(matches!(
        Geometry::parse(&many),
        Err(SymbolError::TooComplex)
    ));
}

#[test]
fn rectangular_artwork_uses_the_fitted_size_and_allows_only_matching_aspects() {
    let wide = r#"<svg viewBox="0 0 48 24"><path d="M0 0H48V24H0Z"/></svg>"#;
    let supplied = SymbolSources {
        small: Some(wide),
        medium: Some(wide),
        large: Some(wide),
    };
    let symbol = VectorSymbol::from_svg(supplied).unwrap();
    let mask = symbol.rasterize_in(100, 16).unwrap();
    assert_eq!((mask.width, mask.height, mask.variant), (32, 16, Medium));
    let mixed = SymbolSources {
        small: Some(wide),
        medium: Some(SQUARE),
        large: None,
    };
    assert!(matches!(
        VectorSymbol::from_svg(mixed),
        Err(SymbolError::InvalidViewBox)
    ));
}
