//! Word and PDF files.
#![allow(clippy::unwrap_used)] // test helpers

use std::{fs, sync::Arc};

use lopdf::{Document, Object, Stream, dictionary};
use tinybinder_core::{
    DocKind, Hub, PagePick,
    config::{Config, Root},
};

/// Pages of 200 × 100 pt, each with a filled square; size and resources sit on the tree.
fn pdf(pages: usize) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let tree = doc.new_object_id();
    let kids: Vec<Object> = (0..pages)
        .map(|i| {
            let content = format!("0 0 0 rg {} 10 20 20 re f", 10 + i * 30);
            let content = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
            doc.add_object(
                dictionary! { "Type" => "Page", "Parent" => tree, "Contents" => content },
            )
            .into()
        })
        .collect();
    doc.objects.insert(
        tree,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => pages as i64,
            "Resources" => dictionary! {},
            "MediaBox" => vec![0.into(), 0.into(), 200.into(), 100.into()],
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => tree });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

fn hub(dir: &std::path::Path) -> Arc<Hub> {
    let hub = Arc::new(Hub::new(dir.join(".history")).unwrap());
    hub.reload(Config {
        roots: vec![Root {
            path: dir.to_path_buf(),
            dollar_math: false,
        }],
        ..Config::default()
    })
    .unwrap();
    hub
}

#[test]
fn pdf_pages_are_drawn_turned_and_reordered() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.pdf"), pdf(3)).unwrap();
    let hub = hub(dir.path());
    let meta = hub.list().remove(0);
    assert_eq!(meta.kind, DocKind::Pdf);
    assert_eq!(hub.pdf_pages(meta.id).unwrap().len(), 3);
    assert!(
        hub.pdf_page(meta.id, 0, 400)
            .unwrap()
            .starts_with("data:image/png;base64,")
    );

    let out = dir.path().join("b.pdf");
    let pick = |page, rotate| PagePick { page, rotate };
    hub.pdf_save(meta.id, &[pick(2, 90), pick(0, 0)], &out)
        .unwrap();
    hub.refresh().unwrap();
    let new = hub
        .list()
        .into_iter()
        .find(|d| d.path.ends_with("b.pdf"))
        .unwrap();
    let sizes = hub.pdf_pages(new.id).unwrap();
    assert_eq!(sizes.len(), 2);
    assert_eq!((sizes[0].width, sizes[0].height), (100.0, 200.0));
    assert_eq!((sizes[1].width, sizes[1].height), (200.0, 100.0));

    // The source is never overwritten and every page is used at most once.
    assert!(hub.pdf_save(meta.id, &[pick(0, 0)], &meta.path).is_err());
    assert!(
        hub.pdf_save(meta.id, &[pick(0, 0), pick(0, 0)], &out)
            .is_err()
    );
    assert!(hub.pdf_save(meta.id, &[], &out).is_err());
}

#[test]
fn damaged_files_give_errors() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("bad.pdf"), b"%PDF-1.7 nothing").unwrap();
    fs::write(dir.path().join("bad.docx"), b"not a zip").unwrap();
    fs::write(dir.path().join("~$lock.docx"), b"x").unwrap();
    let hub = hub(dir.path());
    let docs = hub.list();
    assert_eq!(docs.len(), 2);
    for doc in docs {
        let failed = match doc.kind {
            DocKind::Pdf => hub.pdf_page(doc.id, 0, 100).is_err(),
            _ => hub.open(doc.id).is_err(),
        };
        assert!(failed, "{}", doc.path.display());
    }
}

#[test]
fn word_documents_read_back_as_markdown() {
    let dir = tempfile::tempdir().unwrap();
    let source = "# Title\n\nSome **bold** and *slanted* text with a_b.\n\n## Part\n\n| a | b |\n|---|---|\n| 1 | 2 |\n";
    fs::write(dir.path().join("in.md"), source).unwrap();
    let hub = hub(dir.path());
    let id = hub.list()[0].id;
    hub.export(id, None, &dir.path().join("out.docx")).unwrap();
    hub.refresh().unwrap();
    let word = hub
        .list()
        .into_iter()
        .find(|d| d.kind == DocKind::Word)
        .unwrap();
    let text = hub.markdown_of(word.id).unwrap();
    for expected in [
        "# Title",
        "**bold**",
        "*slanted*",
        "a\\_b",
        "## Part",
        "| **a** | **b** |",
        "| 1 | 2 |",
    ] {
        assert!(text.contains(expected), "{expected} missing from:\n{text}");
    }
    assert!(
        hub.open(word.id)
            .unwrap()
            .html
            .contains("<strong>bold</strong>")
    );
    assert!(hub.save(word.id, "x", None).is_err());
    assert_eq!(hub.search("slanted", 10).unwrap().len(), 2);
}

#[test]
#[cfg(target_os = "macos")] // uses the system textutil
fn rtf_is_converted() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("n.rtf"), r"{\rtf1\ansi Hello \b world\b0 }").unwrap();
    let hub = hub(dir.path());
    let text = hub.markdown_of(hub.list()[0].id).unwrap();
    assert!(text.contains("Hello **world**"), "{text}");
}

#[test]
fn text_formats_are_edited_in_place() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["a.json", "b.yaml", "c.csv", "d.txt"] {
        fs::write(dir.path().join(name), "one\n").unwrap();
    }
    let hub = hub(dir.path());
    for doc in hub.list() {
        let source = hub.source(doc.id).unwrap();
        hub.save(doc.id, "two\n", Some(&source.hash)).unwrap();
        assert_eq!(fs::read_to_string(&doc.path).unwrap(), "two\n");
        assert!(!hub.versions(doc.id).unwrap().is_empty());
    }
    hub.create(0, "new.sql", "select 1").unwrap();
    hub.create(0, "note", "x").unwrap();
    assert!(dir.path().join("new.sql").is_file());
    assert!(dir.path().join("note.md").is_file());
}
