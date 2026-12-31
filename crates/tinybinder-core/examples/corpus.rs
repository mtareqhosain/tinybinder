//! Times the core against real folders: `cargo run --release --example corpus -- <dir>...`

use std::{error::Error, time::Instant};

use tinybinder_core::{
    Hub, RenderWarning,
    config::{Config, Root},
};

fn main() -> Result<(), Box<dyn Error>> {
    let roots = std::env::args()
        .skip(1)
        .map(|p| Root {
            path: p.into(),
            dollar_math: false,
        })
        .collect();
    let start = Instant::now();
    let hub = Hub::new(std::env::temp_dir().join("tinybinder-bench-history"))?;
    println!("setup: {:?}", start.elapsed());
    let start = Instant::now();
    hub.reload(Config {
        roots,
        ignore: Vec::new(),
        files: Vec::new(),
    })?;
    let docs = hub.list();
    let bytes: u64 = docs.iter().map(|d| d.bytes).sum();
    println!(
        "scan+index: {:?} ({} docs, {bytes} bytes, {} issues)",
        start.elapsed(),
        docs.len(),
        hub.issues().len()
    );

    if std::env::var_os("INDEX_ONLY").is_some() {
        return Ok(());
    }
    let (mut diagrams, mut mermaid, mut math, mut broken) = (0, 0, 0, 0);
    let mut times = Vec::new();
    for doc in &docs {
        let start = Instant::now();
        let out = hub.open(doc.id)?;
        times.push((start.elapsed(), doc.bytes, doc.rel_path.clone()));
        diagrams += out.html.matches("data:image/svg+xml").count();
        for w in &out.warnings {
            match w {
                RenderWarning::Mermaid { msg, .. } => {
                    mermaid += 1;
                    println!("mermaid fail in {}: {msg}", doc.rel_path.display());
                }
                RenderWarning::Math { .. } => math += 1,
                RenderWarning::BrokenLink { .. } => broken += 1,
            }
        }
    }
    times.sort();
    println!(
        "diagrams ok {diagrams}, mermaid fail {mermaid}, math fail {math}, broken links {broken}"
    );
    if let (Some(median), Some(max)) = (times.get(times.len() / 2), times.last()) {
        println!(
            "open median {:?}; slowest {:?} ({} bytes, {})",
            median.0,
            max.0,
            max.1,
            max.2.display()
        );
    }
    for q in ["table", "getting started", "instal"] {
        let start = Instant::now();
        let hits = hub.search(q, 20)?;
        println!("search {q:?}: {} hits in {:?}", hits.len(), start.elapsed());
    }
    Ok(())
}
