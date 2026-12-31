//! Exports one file: `cargo run --example export -- <folder> <file name> <out.docx>`

use std::error::Error;

use tinybinder_core::{
    Hub,
    config::{Config, Root},
};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [folder, name, out] = args.as_slice() else {
        return Err("usage: <folder> <file name> <out.docx|out.html>".into());
    };
    let hub = Hub::new(std::env::temp_dir().join("tinybinder-export-history"))?;
    hub.reload(Config {
        roots: vec![Root {
            path: folder.into(),
            dollar_math: false,
        }],
        ignore: Vec::new(),
        files: Vec::new(),
    })?;
    let doc = hub
        .list()
        .into_iter()
        .find(|d| d.rel_path.ends_with(name))
        .ok_or("no such file")?;
    hub.export(doc.id, None, out.as_ref())?;
    Ok(())
}
