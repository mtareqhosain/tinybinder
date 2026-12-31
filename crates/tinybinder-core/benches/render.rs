//! Benchmarks on synthetic documents.

use criterion::{Criterion, criterion_group, criterion_main};
use tinybinder_core::{DocId, LinkResolver, Renderer, SearchIndex, Target};

struct NoLinks;
impl LinkResolver for NoLinks {
    fn resolve(&self, _: &str, _: bool) -> Option<Target> {
        None
    }
    fn dir(&self) -> Option<&std::path::Path> {
        None
    }
}

fn doc(sections: usize) -> String {
    (0..sections)
        .map(|i| format!("## Table dim_user_{i}\n\n| col | type |\n|---|---|\n| id | bigint |\n\nSee [[x]] and `load_{i}`.\n\n```sql\nSELECT id FROM dim_user_{i} WHERE id > {i};\n```\n\n"))
        .collect()
}

fn benches(c: &mut Criterion) {
    let (Ok(renderer), small, large) = (Renderer::new(), doc(50), doc(4000)) else {
        return;
    };
    c.bench_function("render_10kb", |b| {
        b.iter(|| renderer.render(&small, false, &NoLinks))
    });
    let mut group = c.benchmark_group("large");
    group.sample_size(10);
    group.bench_function("render_800kb", |b| {
        b.iter(|| renderer.render(&large, false, &NoLinks))
    });
    group.finish();

    let Ok(mut index) = SearchIndex::new() else {
        return;
    };
    for i in 0..600 {
        if index.upsert(DocId(i), "t", "h", "p", &small).is_err() {
            return;
        }
    }
    if index.commit().is_ok() {
        c.bench_function("search", |b| b.iter(|| index.search("dim_user_7", 20)));
    }
}

criterion_group!(all, benches);
criterion_main!(all);
