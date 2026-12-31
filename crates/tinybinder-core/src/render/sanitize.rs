use std::sync::LazyLock;

use ammonia::Builder;

static DOCUMENT: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut b = Builder::default();
    b.add_tags(["input", "section", "details", "summary"])
        .add_tag_attributes("input", ["type", "checked", "disabled"])
        .add_generic_attributes(["class", "id"])
        .add_url_schemes(["tinybinder-asset"])
        .attribute_filter(|element, attribute, value| {
            // Only ids this renderer generates, so a document cannot shadow app elements.
            if attribute == "id" && !(value.starts_with("h-") || value.starts_with("fn")) {
                return None;
            }
            if element == "input" && attribute == "type" && value != "checkbox" {
                return None;
            }
            Some(value.into())
        });
    b
});

static MATHML: LazyLock<Builder<'static>> = LazyLock::new(|| {
    let mut b = Builder::empty();
    b.add_tags([
        "math",
        "mrow",
        "mi",
        "mn",
        "mo",
        "ms",
        "mtext",
        "mspace",
        "msup",
        "msub",
        "msubsup",
        "mfrac",
        "msqrt",
        "mroot",
        "munder",
        "mover",
        "munderover",
        "mmultiscripts",
        "mprescripts",
        "mtable",
        "mtr",
        "mtd",
        "mpadded",
        "mphantom",
        "menclose",
        "mstyle",
        "semantics",
        "annotation",
        "merror",
        "a",
    ])
    .add_generic_attributes([
        "class",
        "style",
        "display",
        "displaystyle",
        "scriptlevel",
        "mathvariant",
        "stretchy",
        "lspace",
        "rspace",
        "width",
        "height",
        "depth",
        "columnalign",
        "rowspacing",
        "columnspacing",
        "linethickness",
        "accent",
        "accentunder",
        "fence",
        "separator",
        "form",
        "minsize",
        "maxsize",
        "movablelimits",
        "largeop",
        "symmetric",
        "notation",
        "voffset",
        "intent",
        "arg",
        "dir",
        "columnspan",
        "rowspan",
        "mathcolor",
        "mathbackground",
    ]);
    b
});

pub(super) fn document(html: &str) -> String {
    DOCUMENT.clean(html).to_string()
}

pub(super) fn mathml(html: &str) -> String {
    MATHML.clean(html).to_string()
}
