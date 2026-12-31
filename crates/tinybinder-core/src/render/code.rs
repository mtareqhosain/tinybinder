use syntect::{
    html::{ClassStyle, ClassedHTMLGenerator},
    parsing::SyntaxSet,
    util::LinesWithEndings,
};

use super::escape;

/// Blocks larger than this are not highlighted.
const MAX_HIGHLIGHT: usize = 200 * 1024;

pub(super) struct Highlighter {
    syntaxes: SyntaxSet,
}

impl Highlighter {
    pub fn new() -> Self {
        Self {
            syntaxes: two_face::syntax::extra_newlines(),
        }
    }

    /// Code block with `hl-` classes; plain text for unknown languages.
    pub fn html(&self, lang: &str, text: &str) -> String {
        let body = self.highlight(lang, text).unwrap_or_else(|| escape(text));
        format!("<pre class=\"code\"><code>{body}</code></pre>")
    }

    fn highlight(&self, lang: &str, text: &str) -> Option<String> {
        if lang.is_empty() || text.len() > MAX_HIGHLIGHT {
            return None;
        }
        let syntax = self.syntaxes.find_syntax_by_token(lang)?;
        let mut html = ClassedHTMLGenerator::new_with_class_style(
            syntax,
            &self.syntaxes,
            ClassStyle::SpacedPrefixed { prefix: "hl-" },
        );
        for line in LinesWithEndings::from(text) {
            html.parse_html_for_line_which_includes_newline(line).ok()?;
        }
        Some(html.finalize())
    }
}
