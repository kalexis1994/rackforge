//! The symbol profile accepts only filled paths in an origin-based viewBox.
//! XML never reaches a browser, a resource resolver or the display transport.
use roxmltree::{Document, Node, ParsingOptions};
use svgtypes::{SimplePathSegment, SimplifyingPathParser, ViewBox};
use tiny_skia::{FillRule, Path, PathBuilder};

const SVG: &str = "http://www.w3.org/2000/svg";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolError {
    TooComplex,
    InvalidDocument,
    InvalidViewBox,
    UnsupportedElement,
    InvalidPath,
}

pub(super) struct Geometry {
    pub width: f32,
    pub height: f32,
    pub paths: Vec<(Path, FillRule)>,
}

impl Geometry {
    pub fn parse(source: &str) -> Result<Self, SymbolError> {
        if source.len() > 64 * 1024 {
            return Err(SymbolError::TooComplex);
        }
        let options = ParsingOptions {
            nodes_limit: 256,
            ..Default::default()
        };
        let document = Document::parse_with_options(source, options)
            .map_err(|_| SymbolError::InvalidDocument)?;
        let root = document.root_element();
        check_element(root, "svg", &["viewBox"])?;
        let view: ViewBox = root
            .attribute("viewBox")
            .ok_or(SymbolError::InvalidViewBox)?
            .parse()
            .map_err(|_| SymbolError::InvalidViewBox)?;
        if view.x != 0.0
            || view.y != 0.0
            || !(1.0..=4096.0).contains(&view.h)
            || !(1.0..=4096.0).contains(&view.w)
        {
            return Err(SymbolError::InvalidViewBox);
        }

        let mut paths = Vec::new();
        let mut remaining = 2048;
        for node in root.children().filter(Node::is_element) {
            check_element(node, "path", &["d", "fill-rule"])?;
            if node.children().any(|child| child.is_element()) {
                return Err(SymbolError::UnsupportedElement);
            }
            let rule = match node.attribute("fill-rule") {
                None | Some("nonzero") => FillRule::Winding,
                Some("evenodd") => FillRule::EvenOdd,
                _ => return Err(SymbolError::InvalidPath),
            };
            let data = node.attribute("d").ok_or(SymbolError::InvalidPath)?;
            paths.push((parse_path(data, &mut remaining)?, rule));
        }
        if paths.is_empty() {
            return Err(SymbolError::InvalidPath);
        }
        Ok(Self {
            width: view.w as f32,
            height: view.h as f32,
            paths,
        })
    }
}

fn check_element(node: Node<'_, '_>, name: &str, attributes: &[&str]) -> Result<(), SymbolError> {
    if node.tag_name().name() != name
        || !matches!(node.tag_name().namespace(), None | Some(SVG))
        || node.attributes().any(|attribute| {
            attribute.namespace().is_some() || !attributes.contains(&attribute.name())
        })
    {
        return Err(SymbolError::UnsupportedElement);
    }
    Ok(())
}

fn parse_path(data: &str, remaining: &mut usize) -> Result<Path, SymbolError> {
    use SimplePathSegment::*;
    let mut path = PathBuilder::new();
    for segment in SimplifyingPathParser::from(data) {
        *remaining = remaining.checked_sub(1).ok_or(SymbolError::TooComplex)?;
        match segment.map_err(|_| SymbolError::InvalidPath)? {
            MoveTo { x, y } => path.move_to(x as f32, y as f32),
            LineTo { x, y } => path.line_to(x as f32, y as f32),
            Quadratic { x1, y1, x, y } => path.quad_to(x1 as f32, y1 as f32, x as f32, y as f32),
            CurveTo {
                x1,
                y1,
                x2,
                y2,
                x,
                y,
            } => path.cubic_to(
                x1 as f32, y1 as f32, x2 as f32, y2 as f32, x as f32, y as f32,
            ),
            ClosePath => path.close(),
        }
    }
    path.finish().ok_or(SymbolError::InvalidPath)
}
