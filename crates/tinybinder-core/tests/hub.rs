//! Tests.
#![allow(clippy::unwrap_used)]

use std::{fs, path::Path, sync::mpsc, time::Duration};

use tinybinder_core::{
    CoreError, DocId, Hub, TableQuery,
    config::{Config, Root},
    watch::watch,
};

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn config(dir: &Path) -> Config {
    Config {
        ignore: vec!["skip/**".into()],
        files: Vec::new(),
        roots: vec![Root {
            path: dir.to_path_buf(),
            dollar_math: false,
        }],
    }
}

fn corpus() -> (tempfile::TempDir, Hub) {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    write(
        d,
        "a.md",
        "---\nname: alpha\ntags: [x]\n---\n# Users table\n\nThe dim_customer_daily table, see [[beta]].",
    );
    write(
        d,
        "sub/b.md",
        "---\nname: beta\n---\nbeta text, [back](../a.md)",
    );
    write(d, "sub/copy.md", "identical body about replication slots");
    write(d, "copy.md", "identical body about replication slots");
    write(d, "bad.md", "---\n: : [\n---\nstill readable");
    write(d, "secret.pem", "PRIVATEWORD");
    write(d, "skip/no.md", "ignoredword");
    write(d, "node_modules/x.md", "ignoredword");
    fs::write(d.join("binary.md"), [0xff, 0xfe, 0x00]).unwrap();
    // Inside the root but hidden, so it is never indexed.
    let hub = Hub::new(d.join(".history")).unwrap();
    hub.reload(config(d)).unwrap();
    (dir, hub)
}

fn titles(hub: &Hub, q: &str) -> Vec<String> {
    hub.search(q, 10)
        .unwrap()
        .into_iter()
        .map(|h| h.doc.title)
        .collect()
}

#[test]
fn scan_reports_problems_and_skips_non_markdown() {
    let (_dir, hub) = corpus();
    assert_eq!(hub.list().len(), 5);
    let issues = hub.issues();
    assert!(issues.iter().any(|i| i.path.ends_with("bad.md")));
    assert!(issues.iter().any(|i| i.path.ends_with("binary.md")));
    assert!(titles(&hub, "PRIVATEWORD").is_empty());
    assert!(titles(&hub, "ignoredword").is_empty());
}

#[test]
fn search_identifiers_phrases_typos_and_duplicates() {
    let (_dir, hub) = corpus();
    for q in [
        "dim_customer_daily",
        "customer",
        "\"customer daily\"",
        "tabel",
        "Users",
    ] {
        assert_eq!(
            titles(&hub, q).first().map(String::as_str),
            Some("Users table"),
            "{q}"
        );
    }
    let hits = hub.search("replication", 10).unwrap();
    assert_eq!((hits.len(), hits[0].duplicates.len()), (1, 1));
    assert!(
        hits[0]
            .snippet
            .iter()
            .any(|s| s.hit && s.text == "replication")
    );
    for bad in ["", "\"unclosed", "a:b:c", "((("] {
        hub.search(bad, 10).unwrap();
    }
}

#[test]
fn links_and_backlinks() {
    let (_dir, hub) = corpus();
    let list = hub.list();
    let id = |file: &str| {
        list.iter()
            .find(|m| m.rel_path == Path::new(file))
            .unwrap()
            .id
    };
    let a = hub.open(id("a.md")).unwrap();
    assert!(
        a.html.contains(&format!("#doc/{}", id("sub/b.md"))),
        "{}",
        a.html
    );
    assert_eq!(a.backlinks.len(), 1);
    let b = hub.open(id("sub/b.md")).unwrap();
    assert!(
        b.html.contains(&format!("#doc/{}", id("a.md"))),
        "{}",
        b.html
    );
    assert!(a.warnings.is_empty() && b.warnings.is_empty());
}

#[test]
fn reload_tracks_edits_and_deletes() {
    let (dir, hub) = corpus();
    assert!(hub.reload(config(dir.path())).unwrap().is_empty());
    let gone: DocId = hub
        .list()
        .iter()
        .find(|m| m.rel_path == Path::new("sub/b.md"))
        .unwrap()
        .id;
    write(dir.path(), "a.md", "# Renamed\n\nfreshword");
    fs::remove_file(dir.path().join("sub/b.md")).unwrap();
    assert_eq!(hub.reload(config(dir.path())).unwrap().len(), 2);
    assert_eq!(titles(&hub, "freshword"), ["Renamed"]);
    assert!(titles(&hub, "beta").is_empty());
    assert!(matches!(hub.open(gone), Err(CoreError::NotFound(_))));
}

#[cfg(unix)]
#[test]
fn assets_and_symlinks_stay_inside_roots() {
    let (dir, hub) = corpus();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "o.png", "x");
    write(outside.path(), "o.md", "outsideword");
    write(dir.path(), "in.png", "x");
    std::os::unix::fs::symlink(outside.path().join("o.png"), dir.path().join("link.png")).unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("linkdir")).unwrap();
    hub.reload(config(dir.path())).unwrap();
    assert!(hub.asset(&dir.path().join("in.png")).is_ok());
    for bad in [
        outside.path().join("o.png"),
        dir.path().join("link.png"),
        dir.path().join("sub/../../o.png"),
        dir.path().join("secret.pem"),
    ] {
        assert!(hub.asset(&bad).is_err(), "{}", bad.display());
    }
    assert!(titles(&hub, "outsideword").is_empty());
}

#[test]
fn watcher_reports_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(dir.path()).unwrap();
    let (tx, rx) = mpsc::channel();
    let _watch = watch(std::slice::from_ref(&root), move || {
        let _ = tx.send(());
    })
    .unwrap();
    write(&root, "new.md", "hello");
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
}

fn id_of(hub: &Hub, file: &str) -> DocId {
    hub.list()
        .iter()
        .find(|m| m.rel_path == Path::new(file))
        .unwrap()
        .id
}

#[test]
fn save_versions_diff_and_restore() {
    let (dir, hub) = corpus();
    let id = id_of(&hub, "copy.md");
    let first = hub.source(id).unwrap();
    let hash = hub.save(id, "second\n", Some(&first.hash)).unwrap();
    hub.save(id, "third\n", Some(&hash)).unwrap();
    assert_eq!(titles(&hub, "third"), ["copy"]);
    let versions = hub.versions(id).unwrap();
    assert_eq!(versions.len(), 3);
    let oldest = versions[2].at;
    assert!(
        hub.diff(id, oldest)
            .unwrap()
            .iter()
            .any(|l| l.hit && l.text == "+ third")
    );
    hub.restore(id, oldest).unwrap();
    assert_eq!(hub.source(id).unwrap().text, first.text);
    assert_eq!(hub.versions(id).unwrap().len(), 4);
    assert!(!dir.path().join(".copy.md.tinybinder-tmp").exists());
    assert!(
        hub.list()
            .iter()
            .all(|m| !m.path.to_string_lossy().contains(".history"))
    );
}

#[test]
fn save_detects_outside_edits() {
    let (dir, hub) = corpus();
    let id = id_of(&hub, "copy.md");
    let base = hub.source(id).unwrap().hash;
    write(dir.path(), "copy.md", "edited elsewhere");
    assert!(matches!(
        hub.save(id, "mine", Some(&base)),
        Err(CoreError::Conflict)
    ));
    hub.save(id, "mine", None).unwrap();
    // The other edit is recoverable.
    let versions = hub.versions(id).unwrap();
    assert_eq!(versions.len(), 2);
    hub.restore(id, versions[1].at).unwrap();
    assert_eq!(hub.source(id).unwrap().text, "edited elsewhere");
}

#[cfg(unix)]
#[test]
fn create_stays_inside_the_root_and_never_overwrites() {
    let (dir, hub) = corpus();
    let id = hub.create(0, "new/note", "# Fresh").unwrap();
    assert_eq!(hub.source(id).unwrap().text, "# Fresh");
    assert!(dir.path().join("new/note.md").exists());
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("out")).unwrap();
    for bad in [
        "../x",
        "/tmp/x",
        ".hidden",
        "node_modules/x",
        "new/note.md",
        "out/x",
        "out/deeper/x",
    ] {
        assert!(hub.create(0, bad, "no").is_err(), "{bad}");
    }
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    assert!(hub.create(9, "x", "no").is_err());
}

#[test]
fn tables_filter_sort_and_page() {
    let (dir, hub) = corpus();
    write(dir.path(), "t.csv", "\u{feff}name;n\n\"b;x\";10\nA;9\nc;\n");
    write(dir.path(), "u.tsv", "a\tb\n1\t2\t3\n");
    hub.reload(config(dir.path())).unwrap();
    let id = id_of(&hub, "t.csv");
    let mut q = TableQuery {
        sort: Some(1),
        limit: 10,
        ..TableQuery::default()
    };
    let cells = |q: &TableQuery| -> Vec<String> {
        hub.table(id, q)
            .unwrap()
            .rows
            .iter()
            .map(|r| r.cells[0].clone())
            .collect()
    };
    assert_eq!(cells(&q), ["A", "b;x", "c"]);
    q.descending = true;
    assert_eq!(cells(&q), ["b;x", "A", "c"]);
    q.filter = "B;".into();
    assert_eq!(cells(&q), ["b;x"]);
    assert_eq!(
        hub.table(id_of(&hub, "u.tsv"), &q).unwrap().columns.len(),
        3
    );
    assert_eq!(
        titles(&hub, "t.csv").first().map(String::as_str),
        Some("t.csv")
    );
    for result in [hub.open(id).map(drop), hub.export_docx(id).map(drop)] {
        assert!(matches!(result, Err(CoreError::Invalid(_))));
    }
}

#[test]
fn exports_word_and_html() {
    let (dir, hub) = corpus();
    write(
        dir.path(),
        "e.md",
        "# T & co\n\n**bold** & [l](a.md)\n\n- [x] done\n\n| h |\n|---|\n| 1 |\n\n```sql\nSELECT 1 < 2;\n```\n",
    );
    hub.reload(config(dir.path())).unwrap();
    let id = id_of(&hub, "e.md");
    let out = dir.path().join("out.docx");
    hub.export(id, None, &out).unwrap();
    assert!(fs::read(&out).unwrap().starts_with(b"PK"));
    let html = hub.export_html(id, None).unwrap();
    let draft = hub.export_html(id, Some("unsavedword")).unwrap();
    assert!(draft.contains("unsavedword") && !html.contains("unsavedword"));
    assert!(hub.export(id, None, &dir.path().join("e.md")).is_err());
    assert!(html.contains("<table>") && html.contains("<title>T &amp; co</title>"));
    assert!(hub.export(id, None, &dir.path().join("out.exe")).is_err());
}

#[test]
fn single_files_and_folders_can_be_added() {
    let (dir, hub) = corpus();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "data.csv", "a,b\n1,2\n");
    write(outside.path(), "neighbour.md", "neighbourword");
    write(outside.path(), "photo.png", "x");
    let paths = [
        outside.path().join("data.csv"),
        outside.path().join("photo.png"),
        dir.path().join("a.md"),
    ];
    let (ids, rejected) = hub.add_paths(&paths).unwrap();
    assert_eq!((ids.len(), rejected.len()), (2, 1));
    // Only the dropped file is read, not its neighbours; a file inside a root is not repeated.
    assert_eq!(hub.config().files.len(), 1);
    assert!(titles(&hub, "neighbourword").is_empty());
    let query = TableQuery {
        limit: 5,
        ..TableQuery::default()
    };
    assert_eq!(hub.table(ids[0], &query).unwrap().total, 1);
    hub.add_paths(&[outside.path().to_path_buf()]).unwrap();
    assert_eq!(hub.config().roots.len(), 2);
    assert_eq!(titles(&hub, "neighbourword").len(), 1);
}

#[test]
fn table_filter_language_stats_and_export() {
    let (dir, hub) = corpus();
    write(
        dir.path(),
        "p.csv",
        "id,status,amount,at\n1,paid,\"1,200\",12:30\n2,open,5,13:00\n3,paid,-5,\n4,test paid,50,14:00\n",
    );
    hub.reload(config(dir.path())).unwrap();
    let id = id_of(&hub, "p.csv");
    let query = |filter: &str| TableQuery {
        filter: filter.into(),
        limit: 10,
        ..TableQuery::default()
    };
    let ids = |filter: &str| -> String {
        let page = hub.table(id, &query(filter)).unwrap();
        page.rows.iter().map(|r| r.cells[0].as_str()).collect()
    };
    for (filter, expected) in [
        ("paid", "134"),
        ("status=paid", "13"),
        ("STATUS:paid -test", "13"),
        ("status!=paid", "24"),
        ("amount>5", "14"),
        ("amount>=5 amount<=50", "24"),
        ("-5", "3"),
        ("12:30", "1"),
        ("\"test paid\"", "4"),
        ("status:/^o/", "2"),
        ("at=\"\"", "3"),
    ] {
        assert_eq!(ids(filter), expected, "{filter}");
    }
    assert!(hub.table(id, &query("amount>x")).unwrap().error.is_some());
    assert!(hub.table(id, &query("/(/")).unwrap().error.is_some());
    let stats = hub.column_stats(id, &query("status:paid"), 2).unwrap();
    assert_eq!((stats.rows, stats.numbers, stats.sum), (3, 3, Some(1245.0)));
    let out = dir.path().join("out.txt");
    hub.export_table(id, &query("status=open"), &out).unwrap();
    assert_eq!(
        fs::read_to_string(out).unwrap(),
        "id,status,amount,at\n2,open,5,13:00\n"
    );
    assert!(
        hub.export_table(id, &query(""), &dir.path().join("p.csv"))
            .is_err()
    );
}

#[test]
fn search_matches_partial_words_in_markdown() {
    let (dir, hub) = corpus();
    write(
        dir.path(),
        "o.md",
        "# Ledger\n\nPayouts are reconciled nightly. Überweisung too.",
    );
    hub.reload(config(dir.path())).unwrap();
    for q in ["pay", "Pay", "reconc night", "Ledg", "über", "payouts"] {
        assert_eq!(
            titles(&hub, q).first().map(String::as_str),
            Some("Ledger"),
            "{q}"
        );
    }
    let hit = &hub.search("reconc", 1).unwrap()[0];
    assert!(hit.snippet.iter().any(|s| s.hit && s.text == "reconc"));
    // Quoted text and exclusions stay exact.
    assert!(titles(&hub, "\"reconc\"").is_empty());
    assert!(!titles(&hub, "pay -nightly").contains(&"Ledger".to_string()));
}
