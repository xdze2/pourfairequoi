//! Same scenarios as backlog/futur/loro_poc.py and web_demo/test.mjs,
//! plus the file layer (synced folder, conflicted copies) and an app smoke test.

use std::fs;
use std::path::{Path, PathBuf};

use loro::LoroDoc;
use pfq_rs::app::App;
use pfq_rs::model::{self, read_graph};
use pfq_rs::vault::Vault;
use pfq_rs::{ui, view};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn demo_bytes() -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../web_demo/demo_data.loro");
    fs::read(p).expect("web_demo/demo_data.loro (written by the Python PoC)")
}

fn doc() -> LoroDoc {
    let d = LoroDoc::new();
    d.import(&demo_bytes()).unwrap();
    d
}

fn pair() -> (LoroDoc, LoroDoc) {
    let a = doc();
    (a.fork(), a)
}

fn kids(d: &LoroDoc, id: &str) -> Vec<String> {
    read_graph(d).children(id).to_vec()
}

#[test]
fn python_written_file_loads() {
    let g = read_graph(&doc());
    assert_eq!(g.nodes.len(), 33);
    assert_eq!(g.children("AA0001"), ["AB0002", "AB0003", "GB0001"]);
    let mut roots = g.roots();
    roots.sort();
    assert_eq!(roots, ["AA0001", "CA0001", "DA0001", "EA0001", "FA0001"]);
    assert_eq!(g.node("AA0001").unwrap().update_period, Some(30));
}

#[test]
fn concurrent_edits_merge() {
    let (a, b) = pair();
    model::set_field(&a, "AA0001", "description", Some("Learn jazz guitar")).unwrap();
    model::set_field(&b, "AA0001", "comment", Some("motivated!")).unwrap();
    let x = model::add_node(&a, "laptop child", Some("AA0001")).unwrap();
    let y = model::add_node(&b, "phone child", Some("AA0001")).unwrap();
    assert!(model::reorder(&b, "AA0001", "GB0001", -1).unwrap());
    model::sync_pair(&a, &b).unwrap();
    assert_eq!(a.get_deep_value(), b.get_deep_value());
    let g = read_graph(&a);
    let n = g.node("AA0001").unwrap();
    assert_eq!(n.description.as_deref(), Some("Learn jazz guitar"));
    assert_eq!(n.comment.as_deref(), Some("motivated!"));
    let k = kids(&a, "AA0001");
    assert!(k.contains(&x) && k.contains(&y));
    let pos = |id: &str| k.iter().position(|c| c == id).unwrap();
    assert!(pos("GB0001") < pos("AB0003"));
}

#[test]
fn first_child_of_a_leaf_on_both_sides() {
    let (a, b) = pair();
    let x = model::add_node(&a, "laptop", Some("AC0003")).unwrap();
    let y = model::add_node(&b, "phone", Some("AC0003")).unwrap();
    model::sync_pair(&a, &b).unwrap();
    let k = kids(&a, "AC0003");
    assert!(k.contains(&x) && k.contains(&y), "{k:?}");
}

#[test]
fn local_link_refuses_cycle() {
    let d = doc();
    assert!(!model::link(&d, "AB0002", "AA0001").unwrap());
    assert!(!model::link(&d, "AA0001", "AA0001").unwrap());
}

#[test]
fn merge_made_cycle_is_repaired_identically() {
    let (a, b) = pair();
    assert!(model::link(&a, "AA0001", "DA0001").unwrap());
    assert!(model::link(&b, "DA0001", "AA0001").unwrap());
    model::sync_pair(&a, &b).unwrap();
    assert!(model::find_cycle(&read_graph(&a)).is_some());
    let ra = model::repair_cycles(&a).unwrap();
    let rb = model::repair_cycles(&b).unwrap();
    assert_eq!(ra, rb);
    // same edge as the JS demo drops
    assert_eq!(ra, [("DA0001".to_string(), "AA0001".to_string())]);
    model::sync_pair(&a, &b).unwrap();
    assert!(model::find_cycle(&read_graph(&a)).is_none());
    assert_eq!(a.get_deep_value(), b.get_deep_value());
}

#[test]
fn delete_wins_over_edit() {
    let (a, b) = pair();
    model::delete_node(&b, "AB0003").unwrap();
    model::set_field(&a, "AB0003", "comment", Some("edited")).unwrap();
    model::sync_pair(&a, &b).unwrap();
    assert!(read_graph(&a).node("AB0003").is_none());
    assert!(!kids(&a, "AA0001").contains(&"AB0003".to_string()));
}

#[test]
fn node_view_matches_js_demo() {
    let g = read_graph(&doc());
    let rows = view::build_node_view(&g, "AB0002");
    let lines: Vec<String> = rows
        .iter()
        .filter(|r| matches!(r.role, view::Role::Parent | view::Role::Child))
        .map(|r| {
            let prefix: String = view::tree_prefix(r).into_iter().map(|(s, _)| s).collect();
            format!("{prefix} {}", g.node(r.id.as_ref().unwrap()).unwrap().label())
        })
        .collect();
    assert_eq!(lines, ["╭──@ Learn guitar", "╰──○ Find tutorials online"]);
}

// ── File layer ──────────────────────────────────────────────────────────────

fn device_dirs() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let (la, ph) = (tmp.path().join("laptop"), tmp.path().join("phone"));
    for d in [&la, &ph] {
        fs::create_dir(d).unwrap();
        fs::write(d.join("pfq.loro"), demo_bytes()).unwrap();
    }
    (tmp, la.join("pfq.loro"), ph.join("pfq.loro"))
}

/// What a sync client does: replace one device's file with the other's.
fn sync_client_copies(from: &Path, to: &Path) {
    fs::copy(from, to).unwrap();
}

#[test]
fn synced_folder_overwrite_is_merged_not_lost() {
    let (_tmp, laptop_path, phone_path) = device_dirs();
    let (mut laptop, _) = Vault::open(&laptop_path).unwrap();
    let (mut phone, _) = Vault::open(&phone_path).unwrap();

    model::set_field(&laptop.doc, "AA0001", "comment", Some("from the laptop")).unwrap();
    laptop.save().unwrap();
    let id = model::add_node(&phone.doc, "from the phone", Some("AA0001")).unwrap();
    phone.save().unwrap();

    // the sync client overwrites the laptop's file with the phone's version
    sync_client_copies(&phone_path, &laptop_path);
    let r = laptop.poll().unwrap();
    assert!(r.merged_disk);
    let g = read_graph(&laptop.doc);
    assert_eq!(g.node("AA0001").unwrap().comment.as_deref(), Some("from the laptop"));
    assert!(g.children("AA0001").contains(&id));

    // the laptop rewrote the merged file; the sync client brings it to the phone
    sync_client_copies(&laptop_path, &phone_path);
    phone.poll().unwrap();
    assert_eq!(laptop.doc.get_deep_value(), phone.doc.get_deep_value());
}

#[test]
fn conflicted_copy_is_merged_and_removed() {
    let (_tmp, laptop_path, phone_path) = device_dirs();
    let (mut phone, _) = Vault::open(&phone_path).unwrap();
    model::set_field(&phone.doc, "DA0001", "comment", Some("from the phone")).unwrap();
    phone.save().unwrap();

    let dir = laptop_path.parent().unwrap();
    let copy = dir.join("pfq.sync-conflict-20261202-101500-ABCDEFG.loro");
    fs::copy(&phone_path, &copy).unwrap();
    let dropbox = dir.join("pfq (phone's conflicted copy 2026-12-02).loro");
    fs::copy(&phone_path, &dropbox).unwrap();
    fs::write(dir.join("unrelated-conflict.loro"), b"not ours").unwrap();

    let (laptop, report) = Vault::open(&laptop_path).unwrap();
    assert_eq!(report.conflict_files.len(), 2);
    assert!(!copy.exists() && !dropbox.exists());
    assert!(dir.join("unrelated-conflict.loro").exists());
    assert_eq!(
        read_graph(&laptop.doc).node("DA0001").unwrap().comment.as_deref(),
        Some("from the phone")
    );
    // and it is on disk
    let (reopened, _) = Vault::open(&laptop_path).unwrap();
    assert_eq!(reopened.doc.get_deep_value(), laptop.doc.get_deep_value());
}

#[test]
fn corrupt_conflicted_copy_is_left_alone() {
    let (_tmp, laptop_path, _) = device_dirs();
    let bad = laptop_path.with_file_name("pfq.sync-conflict-x.loro");
    fs::write(&bad, b"garbage").unwrap();
    let (_v, report) = Vault::open(&laptop_path).unwrap();
    assert!(report.conflict_files.is_empty());
    assert!(bad.exists());
}

#[test]
fn new_vault_is_created_on_first_change() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("new.loro");
    let (mut v, _) = Vault::open(&path).unwrap();
    assert!(!path.exists());
    model::add_node(&v.doc, "First goal", None).unwrap();
    v.save().unwrap();
    let (again, _) = Vault::open(&path).unwrap();
    assert_eq!(read_graph(&again.doc).roots().len(), 1);
}

// ── App ─────────────────────────────────────────────────────────────────────

fn key(c: KeyCode) -> KeyEvent {
    KeyEvent::new(c, KeyModifiers::NONE)
}

fn type_text(app: &mut App, s: &str) {
    for ch in s.chars() {
        app.on_key(key(KeyCode::Char(ch)));
    }
}

#[test]
fn app_keys_append_link_and_save() {
    let (_tmp, path, _) = device_dirs();
    let (vault, report) = Vault::open(&path).unwrap();
    let mut app = App::new(vault, report);

    // open the first root, append a child
    app.on_key(key(KeyCode::Enter));
    let root = app.view.clone().expect("navigated");
    app.on_key(key(KeyCode::Char('a')));
    type_text(&mut app, "Written from rust");
    app.on_key(key(KeyCode::Enter));
    assert!(ui::render_to_text(&app).contains("Written from rust"));

    // try to link the root under its own new child: refused
    app.on_key(key(KeyCode::Up));
    while app.cursor_row().unwrap().id.as_deref() != Some(&root) {
        app.on_key(key(KeyCode::Up));
    }
    app.on_key(key(KeyCode::Char('z')));
    type_text(&mut app, "written from");
    app.on_key(key(KeyCode::Enter));
    match &app.mode {
        pfq_rs::app::Mode::Link { error, .. } => assert!(error.as_deref().unwrap().contains("cycle")),
        m => panic!("expected link mode with an error, got {m:?}"),
    }
    app.on_key(key(KeyCode::Esc));

    // saved on disk, readable by a fresh process
    let (reopened, _) = Vault::open(&path).unwrap();
    let g = read_graph(&reopened.doc);
    assert!(g.nodes.values().any(|n| n.label() == "Written from rust"));

    // drawing does not panic, in a wide and a narrow terminal
    for (w, h) in [(120, 30), (50, 20)] {
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
        t.draw(|f| ui::draw(f, &app)).unwrap();
    }
}
