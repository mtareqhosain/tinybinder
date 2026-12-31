//! PDF files: pages drawn to images, and a new file built from chosen, turned pages.

use std::{
    io::Cursor,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use hayro::{
    PixmapSettings, RenderCache, RenderSettings, hayro_interpret::InterpreterSettings,
    hayro_syntax::Pdf, render, vello_cpu::color::palette::css::WHITE,
};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};

use crate::CoreError;

/// Pixel limit of one page side.
const MAX_SIDE: f32 = 4000.0;

/// Page size in points, after rotation.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct PageSize {
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// One page of a new file.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct PagePick {
    /// Page number in the source, from 0.
    pub page: usize,
    /// Extra clockwise rotation in degrees, a multiple of 90.
    pub rotate: i64,
}

fn invalid(what: &str) -> CoreError {
    CoreError::Invalid(format!("cannot read this PDF: {what}"))
}

// A damaged file must give a message, not take the app down.
fn guarded<T>(work: impl FnOnce() -> Result<T, CoreError>) -> Result<T, CoreError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(invalid("the file is damaged")))
}

fn load(bytes: Arc<Vec<u8>>) -> Result<Pdf, CoreError> {
    Pdf::new(bytes).map_err(|_| invalid("it is damaged or protected by a password"))
}

pub(crate) fn pages(bytes: Arc<Vec<u8>>) -> Result<Vec<PageSize>, CoreError> {
    guarded(|| {
        Ok(load(bytes)?
            .pages()
            .iter()
            .map(|p| {
                let (width, height) = p.render_dimensions();
                PageSize { width, height }
            })
            .collect())
    })
}

/// Page `number` as a PNG data URI, `width` pixels wide.
pub(crate) fn image(bytes: Arc<Vec<u8>>, number: usize, width: u32) -> Result<String, CoreError> {
    guarded(|| {
        let pdf = load(bytes)?;
        let page = pdf
            .pages()
            .get(number)
            .ok_or_else(|| invalid("no such page"))?;
        let (w, h) = page.render_dimensions();
        let scale = (width as f32 / w).min(MAX_SIDE / w.max(h)).max(0.05);
        let pixmap = render(
            page,
            &RenderCache::new(),
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings {
                x_scale: scale,
                y_scale: scale,
                bg_color: WHITE,
            },
        );
        let png = pixmap
            .into_png()
            .map_err(|_| invalid("page cannot be drawn"))?;
        let mut uri = String::from("data:image/png;base64,");
        STANDARD.encode_string(png, &mut uri);
        Ok(uri)
    })
}

/// A value a page may inherit from the page tree above it.
fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut node = doc.get_dictionary(page).ok()?;
    // Bounded, in case the tree loops back on itself.
    for _ in 0..64 {
        if let Ok(value) = node.get(key) {
            return Some(value.clone());
        }
        node = doc
            .get_dictionary(node.get(b"Parent").ok()?.as_reference().ok()?)
            .ok()?;
    }
    None
}

/// Builds a new PDF holding `picks` in order. Each source page can be used once.
pub(crate) fn assemble(bytes: &[u8], picks: &[PagePick]) -> Result<Vec<u8>, CoreError> {
    guarded(|| {
        let mut doc = Document::load_mem(bytes).map_err(|_| invalid("it is damaged"))?;
        if doc.is_encrypted() {
            return Err(invalid("protected files cannot be changed"));
        }
        if picks.is_empty() {
            return Err(CoreError::Invalid("keep at least one page".into()));
        }
        let all: Vec<ObjectId> = doc.get_pages().into_values().collect();
        let root = doc
            .catalog()
            .and_then(|c| c.get(b"Pages"))
            .and_then(Object::as_reference)
            .map_err(|_| invalid("no page tree"))?;
        let mut kids = Vec::new();
        let mut used = vec![false; all.len()];
        let mut changed: Vec<(ObjectId, Dictionary)> = Vec::new();
        for pick in picks {
            let id = *all.get(pick.page).ok_or_else(|| invalid("no such page"))?;
            if std::mem::replace(&mut used[pick.page], true) || pick.rotate % 90 != 0 {
                return Err(CoreError::Invalid("invalid page list".into()));
            }
            let mut page = doc
                .get_dictionary(id)
                .map_err(|_| invalid("bad page"))?
                .clone();
            // Pages move directly under the root, so they take along what they inherited.
            for key in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
                if let Some(value) = inherited(&doc, id, key) {
                    page.set(key, value);
                }
            }
            let rotate = page.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0);
            page.set("Rotate", (rotate + pick.rotate).rem_euclid(360));
            page.set("Parent", root);
            kids.push(Object::Reference(id));
            changed.push((id, page));
        }
        for (id, page) in changed {
            doc.objects.insert(id, Object::Dictionary(page));
        }
        let count = i64::try_from(kids.len()).unwrap_or(i64::MAX);
        let tree = doc
            .get_object_mut(root)
            .and_then(Object::as_dict_mut)
            .map_err(|_| invalid("no page tree"))?;
        tree.set("Kids", kids);
        tree.set("Count", count);
        doc.prune_objects();
        let mut out = Cursor::new(Vec::new());
        doc.save_to(&mut out).map_err(|_| invalid("cannot write"))?;
        Ok(out.into_inner())
    })
}
