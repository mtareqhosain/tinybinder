//! Tests.
#![allow(clippy::unwrap_used)]

use std::path::Path;

use proptest::prelude::*;
use tinybinder_core::{DocId, LinkResolver, RenderWarning, Rendered, Renderer, Target};

struct Links;
impl LinkResolver for Links {
    fn resolve(&self, target: &str, _wiki: bool) -> Option<Target> {
        (target == "known").then_some(Target {
            doc: DocId(1),
            anchor: None,
        })
    }
    fn dir(&self) -> Option<&Path> {
        Some(Path::new("/docs/sub"))
    }
}

fn render(src: &str) -> Rendered {
    Renderer::new().unwrap().render(src, false, &Links)
}

#[test]
fn gfm_features() {
    let html = render("| a |\n|---|\n| 1 |\n\n- [x] done\n\n~~gone~~\n\n> [!NOTE]\n> hi").html;
    for part in ["<table>", "type=\"checkbox\"", "<del>", "markdown-alert"] {
        assert!(html.contains(part), "{part} missing in {html}");
    }
}

#[test]
fn hostile_input_is_neutralised() {
    let out = render(concat!(
        "<script>alert(1)</script>\n\n",
        "<img src=x onerror=alert(1)>\n\n",
        "[x](javascript:alert(1))\n\n",
        "<a href=\"javascript:alert(1)\">y</a>\n\n",
        "<svg><script>alert(1)</script></svg>\n\n",
        "<iframe src=\"https://e.example\"></iframe>\n\n",
        "<div id=\"ui-search\" style=\"position:fixed\">z</div>\n\n",
        "```\n<script>alert(2)</script>\n```\n",
    ));
    let html = out.html.to_lowercase();
    for bad in [
        "<script",
        "onerror",
        "javascript:",
        "<iframe",
        "<svg",
        "ui-search",
        "position:fixed",
    ] {
        assert!(!html.contains(bad), "{bad} survived in {html}");
    }
}

#[test]
fn placeholders_cannot_be_forged() {
    let out = render("tinybinder-slot-0000000000000000-0-end\n\n```rust\nfn a() {}\n```\n");
    assert!(out.html.contains("tinybinder-slot-0000000000000000-0-end"));
    assert_eq!(out.html.matches("<pre").count(), 1);
}

#[test]
fn links_toc_and_images() {
    let out = render("# A B\n\n[[known]] [[nope]] [a](#a-b) ![i](p.png)");
    assert_eq!(out.toc[0].anchor, "h-a-b");
    assert!(out.html.contains("id=\"h-a-b\""), "{}", out.html);
    assert!(out.html.contains("#doc/0000000000000001"));
    assert!(out.html.contains("href=\"#h-a-b\""));
    let image = if cfg!(windows) {
        "http://tinybinder-asset.localhost/%5Cdocs%5Csub%5Cp%2Epng"
    } else {
        "tinybinder-asset://localhost/%2Fdocs%2Fsub%2Fp%2Epng"
    };
    assert!(out.html.contains(image), "{}", out.html);
    assert_eq!(
        out.warnings,
        vec![RenderWarning::BrokenLink {
            target: "nope".into()
        }]
    );
}

#[test]
fn code_is_highlighted_and_escaped() {
    let html = render("```sql\nSELECT '<b>' FROM t;\n```").html;
    assert!(html.contains("hl-") && !html.contains("<b>"), "{html}");
}

#[test]
fn dollar_signs_are_not_math_by_default() {
    let src = "DO $$ BEGIN END $$; costs $5 and $6";
    assert!(!render(src).html.contains("<math"));
    let on = Renderer::new().unwrap().render("$x^2$", true, &Links);
    assert!(on.html.contains("<math"), "{}", on.html);
}

#[test]
fn ten_formulas() {
    let formulas = [
        r"x = \frac{-b \pm \sqrt{b^2-4ac}}{2a}",
        r"\sum_{i=1}^{n} i = \frac{n(n+1)}{2}",
        r"\int_0^\infty e^{-x^2}\,dx = \frac{\sqrt{\pi}}{2}",
        r"\begin{pmatrix} a & b \\ c & d \end{pmatrix}",
        r"\begin{aligned} a &= b + c \\ d &= e \end{aligned}",
        r"f(x) = \begin{cases} 1 & x > 0 \\ 0 & \text{otherwise} \end{cases}",
        r"\lim_{x \to 0} \frac{\sin x}{x} = 1",
        r"P(A \mid B) = \frac{P(B \mid A)\,P(A)}{P(B)}",
        r"\mathbb{E}[X] = \mu, \quad \operatorname{Var}(X) = \sigma^2",
        r"\left\lVert \vec{v} \right\rVert_2 \leq \hat{\alpha}",
    ];
    for f in formulas {
        let out = render(&format!("```math\n{f}\n```"));
        assert!(out.warnings.is_empty(), "{f}: {:?}", out.warnings);
        assert!(out.html.contains("<math"), "{f}: {}", out.html);
    }
}

#[test]
fn diagrams_render_and_bad_ones_fall_back() {
    for src in ["flowchart LR\n A-->B", "sequenceDiagram\n A->>B: hi"] {
        let out = render(&format!("```mermaid\n{src}\n```"));
        assert!(out.warnings.is_empty(), "{:?}", out.warnings);
        assert!(
            out.html.contains("data:image/svg+xml;base64,"),
            "{}",
            out.html
        );
    }
    let bad = render("```mermaid\nnot a diagram <x>\n```");
    assert!(matches!(
        bad.warnings[..],
        [RenderWarning::Mermaid { line: 1, .. }]
    ));
    assert!(bad.html.contains("not a diagram &lt;x&gt;"), "{}", bad.html);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn never_panics_or_emits_script(src in "\\PC{0,300}|([#>|`*\\[\\]<>$!a-z \n]{0,300})") {
        let html = render(&src).html.to_lowercase();
        prop_assert!(!html.contains("<script"));
    }
}
