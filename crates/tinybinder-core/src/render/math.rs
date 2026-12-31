use math_core::{LatexToMathML, MathCoreConfig, MathDisplay};

use super::sanitize;
use crate::CoreError;

pub(super) struct Math(LatexToMathML);

impl Math {
    pub fn new() -> Result<Self, CoreError> {
        LatexToMathML::new(MathCoreConfig::default(), Vec::new())
            .map(Self)
            .map_err(|_| CoreError::Render("math converter".to_string()))
    }

    pub fn html(&self, tex: &str, block: bool) -> Result<String, String> {
        let display = if block {
            MathDisplay::Block
        } else {
            MathDisplay::Inline
        };
        let result = self
            .0
            .convert_with_local_state(tex.trim(), display)
            .map_err(|e| e.to_string())?;
        Ok(sanitize::mathml(&result.mathml))
    }
}
