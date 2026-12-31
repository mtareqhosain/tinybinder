use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use merman::OperationControl;

const DEADLINE: Duration = Duration::from_secs(5);

pub(super) struct Mermaid(merman::Renderer);

impl Mermaid {
    pub fn new() -> Self {
        Self(merman::Renderer::new())
    }

    /// The SVG goes into an `<img>`, where scripts in it cannot run.
    pub fn html(&self, source: &str) -> Result<String, String> {
        let control = OperationControl::new().with_deadline(DEADLINE);
        let out = self
            .0
            .render_svg_with(source, self.0.default_svg_request(), control)
            .map_err(|e| e.to_string())?;
        let data = STANDARD.encode(out.svg());
        Ok(format!(
            "<p class=\"diagram\"><img alt=\"Mermaid diagram\" src=\"data:image/svg+xml;base64,{data}\"></p>"
        ))
    }
}
