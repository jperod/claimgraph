//! Python bindings. Everything except PNG rendering goes through the same JSON requests as the browser.

use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use resvg::{tiny_skia, usvg};

const REGULAR: &[u8] = include_bytes!("../fonts/Inter-Regular.ttf");
const SEMI_BOLD: &[u8] = include_bytes!("../fonts/Inter-SemiBold.ttf");
const BROWSER_MODULE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/browser.wasm"));

/// A picture of a very large graph gets smaller, because each pixel takes 4 bytes of memory while it is drawn.
const MOST_PIXELS: f32 = 50e6;

#[pymodule]
mod _core {
    use super::*;

    /// Answers one JSON request with one JSON response.
    #[pyfunction]
    fn run(py: Python<'_>, request: &str) -> String {
        py.detach(|| claimgraph_core::run(request))
    }

    /// Renders an SVG as a PNG, `scale` times its size in pixels.
    #[pyfunction]
    fn png(py: Python<'_>, svg: &str, scale: f32) -> PyResult<Vec<u8>> {
        py.detach(|| render(svg, scale)).map_err(PyValueError::new_err)
    }

    /// The compiled WebAssembly module for the page.
    #[pyfunction]
    fn browser_module() -> &'static [u8] {
        BROWSER_MODULE
    }

    /// The page's fonts as pairs of weight and file.
    #[pyfunction]
    fn fonts() -> [(u16, &'static [u8]); 2] {
        [(400, REGULAR), (600, SEMI_BOLD)]
    }
}

fn render(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    // Only the fonts in this package, so that the picture is the same on every computer.
    let fonts = usvg::FontdbResolver::new(|| {
        let mut database = usvg::fontdb::Database::new();
        database.load_font_data(REGULAR.to_vec());
        database.load_font_data(SEMI_BOLD.to_vec());
        database
    });
    let resolvers = usvg::Resolvers { font: &fonts, ..usvg::Resolvers::default() };
    let tree = usvg::Tree::from_str(svg, &usvg::Options::default(), &resolvers)
        .map_err(|error| error.to_string())?;
    let area = tree.size().width() * tree.size().height();
    let scale = scale.min((MOST_PIXELS / area).sqrt());
    let size = tree.size().to_int_size().scale_by(scale).ok_or("the picture has no size")?;
    let mut pixels = tiny_skia::Pixmap::new(size.width(), size.height()).ok_or("the picture is too large")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixels.as_mut());
    pixels.encode_png().map_err(|error| error.to_string())
}
