//! In-memory full-text index, rebuilt at start.
//!
//! The default tokenizer splits on `_`, so `dim_customer_daily` is searched as the phrase
//! of its parts, and each part can be searched on its own. Plain words also match the start of
//! longer words, so results appear while typing.

use std::ops::Range;

use tantivy::{
    Index, IndexReader, IndexWriter, ReloadPolicy, TantivyDocument, Term,
    collector::TopDocs,
    query::{BooleanQuery, BoostQuery, FuzzyTermQuery, Occur, Query, QueryParser},
    schema::{Field, INDEXED, STORED, Schema, TEXT, Value},
};

use crate::{CoreError, DocId, Segment};

/// A raw result: document, score and snippet.
pub struct Match {
    /// Document.
    pub id: DocId,
    /// Relevance.
    pub score: f32,
    /// Snippet.
    pub snippet: Vec<Segment>,
}

#[derive(Clone, Copy)]
struct Fields {
    id: Field,
    title: Field,
    headings: Field,
    path: Field,
    body: Field,
}

/// The index.
pub struct SearchIndex {
    index: Index,
    writer: IndexWriter,
    reader: IndexReader,
    fields: Fields,
}

impl SearchIndex {
    /// An empty index.
    pub fn new() -> Result<Self, CoreError> {
        let mut s = Schema::builder();
        let fields = Fields {
            id: s.add_u64_field("id", INDEXED | STORED),
            title: s.add_text_field("title", TEXT),
            headings: s.add_text_field("headings", TEXT),
            path: s.add_text_field("path", TEXT),
            body: s.add_text_field("body", TEXT | STORED),
        };
        let index = Index::create_in_ram(s.build());
        let writer = index.writer_with_num_threads(1, 50_000_000)?;
        let reader = index
            .reader_builder()
            .reload_policy(ReloadPolicy::Manual)
            .try_into()?;
        Ok(Self {
            index,
            writer,
            reader,
            fields,
        })
    }

    /// Adds or replaces a document. Visible after [`Self::commit`].
    pub fn upsert(
        &mut self,
        id: DocId,
        title: &str,
        headings: &str,
        path: &str,
        body: &str,
    ) -> Result<(), CoreError> {
        self.remove(id);
        let f = self.fields;
        let mut doc = TantivyDocument::default();
        doc.add_u64(f.id, id.0);
        doc.add_text(f.title, title);
        doc.add_text(f.headings, headings);
        doc.add_text(f.path, path);
        doc.add_text(f.body, body);
        self.writer.add_document(doc)?;
        Ok(())
    }

    /// Removes a document. Visible after [`Self::commit`].
    pub fn remove(&mut self, id: DocId) {
        self.writer
            .delete_term(Term::from_field_u64(self.fields.id, id.0));
    }

    /// Makes changes searchable.
    pub fn commit(&mut self) -> Result<(), CoreError> {
        self.writer.commit()?;
        self.reader.reload()?;
        Ok(())
    }

    fn parser(&self, fuzzy: bool) -> QueryParser {
        let f = self.fields;
        let mut p = QueryParser::for_index(&self.index, vec![f.title, f.headings, f.path, f.body]);
        p.set_conjunction_by_default();
        p.set_field_boost(f.title, 3.0);
        p.set_field_boost(f.headings, 2.0);
        if fuzzy {
            for field in [f.title, f.headings, f.body] {
                p.set_field_fuzzy(field, false, 1, true);
            }
        }
        p
    }

    /// Never fails on bad syntax. Retries with one typo allowed when nothing matches.
    pub fn search(&self, q: &str, limit: usize) -> Result<Vec<Match>, CoreError> {
        if q.trim().is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let terms = words(q);
        let (mut query, _) = self.parser(false).parse_query_lenient(q);
        // Quotes and operators mean the user wants exactly what was written.
        let plain = !q.contains(['"', ':', '*', '^', '(', '[', '+'])
            && !q
                .split_whitespace()
                .any(|w| w.starts_with('-') || matches!(w, "AND" | "OR" | "NOT"));
        if plain && !terms.is_empty() {
            query = Box::new(BooleanQuery::new(vec![
                (Occur::Should, query),
                (Occur::Should, self.prefixes(&terms)),
            ]));
        }
        let hits = self.run(&*query, &terms, limit)?;
        if !hits.is_empty() {
            return Ok(hits);
        }
        let (query, _) = self.parser(true).parse_query_lenient(q);
        self.run(&*query, &terms, limit)
    }

    /// Every word must start some word of the document.
    fn prefixes(&self, terms: &[String]) -> Box<dyn Query> {
        let f = self.fields;
        let all = terms
            .iter()
            .map(|word| {
                let fields = [
                    (f.title, 3.0),
                    (f.headings, 2.0),
                    (f.path, 1.0),
                    (f.body, 1.0),
                ]
                .map(|(field, boost)| {
                    let term = Term::from_field_text(field, word);
                    let query = Box::new(FuzzyTermQuery::new_prefix(term, 0, true));
                    (
                        Occur::Should,
                        Box::new(BoostQuery::new(query, boost)) as Box<dyn Query>,
                    )
                });
                (
                    Occur::Must,
                    Box::new(BooleanQuery::new(fields.into())) as Box<dyn Query>,
                )
            })
            .collect();
        Box::new(BooleanQuery::new(all))
    }

    fn run(
        &self,
        query: &dyn Query,
        terms: &[String],
        limit: usize,
    ) -> Result<Vec<Match>, CoreError> {
        let searcher = self.reader.searcher();
        let top = searcher.search(query, &TopDocs::with_limit(limit).order_by_score())?;
        let mut out = Vec::with_capacity(top.len());
        for (score, address) in top {
            let doc: TantivyDocument = searcher.doc(address)?;
            let Some(id) = doc.get_first(self.fields.id).and_then(|v| v.as_u64()) else {
                continue;
            };
            let body = doc
                .get_first(self.fields.body)
                .and_then(|v| v.as_str())
                .unwrap_or_default();
            out.push(Match {
                id: DocId(id),
                score,
                snippet: snippet(body, terms),
            });
        }
        Ok(out)
    }
}

/// Words as the index sees them: runs of letters and digits, lowercased.
fn words(q: &str) -> Vec<String> {
    q.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// About 180 characters around the first match, with every match marked.
fn snippet(body: &str, terms: &[String]) -> Vec<Segment> {
    // ASCII lowering keeps byte offsets the same as in the original.
    let lower = body.to_ascii_lowercase();
    let first = terms
        .iter()
        .filter_map(|t| lower.find(t))
        .min()
        .unwrap_or(0);
    let start = body.floor_char_boundary(first.saturating_sub(60));
    let end = body.floor_char_boundary((start + 180).min(body.len()));
    let text = &body[start..end];
    let mut ranges: Vec<Range<usize>> = terms
        .iter()
        .flat_map(|t| {
            lower[start..end]
                .match_indices(t.as_str())
                .map(|(i, m)| i..i + m.len())
        })
        .collect();
    ranges.sort_by_key(|r| r.start);
    let mut out = Vec::new();
    let mut pos = 0;
    let mut push = |a: usize, b: usize, hit: bool| {
        if let Some(part) = text.get(a..b).filter(|p| !p.is_empty()) {
            out.push(Segment {
                text: part.to_string(),
                hit,
            });
        }
    };
    for r in ranges {
        let from = r.start.max(pos);
        if r.end <= from {
            continue;
        }
        push(pos, from, false);
        push(from, r.end, true);
        pos = r.end;
    }
    push(pos, text.len(), false);
    out
}
