//! Ways of losing work that must stay closed.

use crate_core::buffer::{Cursor, EncodingInfo, TextBuffer};
use crate_core::find::{replace_all_in_buffer, replacement_at};
use std::path::PathBuf;

/// A new, empty folder for one test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crate-safety-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn more_edits_than_the_history_holds_are_still_one_step() {
    let mut b = TextBuffer::from_str(&"a ".repeat(600));
    b.insert_at(0, ">", Cursor::default());
    let before = b.text();
    let edits: Vec<_> = (0..600).map(|i| (1 + i * 2, 2 + i * 2, "b".to_owned())).collect();
    b.edit_many(&edits, Cursor::default());
    assert_eq!(b.text(), format!(">{}", "b ".repeat(600)));
    b.undo(Cursor::default());
    assert_eq!(b.text(), before);
    b.undo(Cursor::default());
    assert_eq!(b.text(), "a ".repeat(600), "the older history is still there");
}

#[test]
fn replacing_stays_one_step_when_the_history_is_full() {
    let mut b = TextBuffer::from_str("");
    for i in 0..600 {
        b.insert_at(i, "x", Cursor::default());
    }
    let before = b.text();
    b.replace_range(0, 3, "y", Cursor::default());
    b.undo(Cursor::default());
    assert_eq!(b.text(), before);
}

#[test]
fn new_text_after_save_and_undo_counts_as_unsaved() {
    let path = folder("revision").join("a.txt");
    let mut b = TextBuffer::from_str("");
    b.insert_at(0, "a", Cursor::default());
    b.save_file(&path).unwrap();
    b.undo(Cursor::default());
    b.insert_at(0, "b", Cursor::default());
    assert!(b.modified);
    b.undo(Cursor::default());
    b.redo(Cursor::default());
    assert!(b.modified);
}

#[test]
fn whole_text_changes_open_folds() {
    let mut b = TextBuffer::from_str("fn a() {\n    x\n}\n");
    b.fold(0, 1);
    replace_all_in_buffer(&mut b, "fn", "\n\nfn", true, false, Cursor::default()).unwrap();
    assert!(b.folds().is_empty());
}

#[test]
fn a_file_that_is_not_utf8_is_never_written_over() {
    let path = folder("latin1").join("a.txt");
    std::fs::write(&path, b"caf\xe9\n").unwrap();
    let mut b = TextBuffer::load_file(&path).unwrap();
    assert!(b.read_only);
    b.read_only = false;
    b.set_format(b.eol, EncodingInfo::Utf8 { bom: true });
    b.insert_at(0, "x", Cursor::default());
    assert!(b.save_file(&path).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"caf\xe9\n");
}

#[test]
fn a_change_made_by_another_program_is_not_overwritten_unasked() {
    let path = folder("changed").join("a.txt");
    std::fs::write(&path, "one").unwrap();
    let mut b = TextBuffer::load_file(&path).unwrap();
    b.insert_at(0, "mine ", Cursor::default());
    std::fs::write(&path, "one, and theirs").unwrap();
    assert!(b.save_file(&path).is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "one, and theirs");
    assert!(b.modified);
    b.save_file(&path).unwrap();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "mine one", "asked twice, it overwrites");
    b.insert_at(0, "!", Cursor::default());
    b.save_file(&path).unwrap();
}

#[test]
fn reloading_takes_note_of_the_file_as_it_is_now() {
    let path = folder("reload").join("a.txt");
    std::fs::write(&path, "one").unwrap();
    let mut b = TextBuffer::load_file(&path).unwrap();
    std::fs::write(&path, "one two").unwrap();
    b.reload(&path, Cursor::default()).unwrap();
    b.insert_at(0, "x", Cursor::default());
    b.save_file(&path).unwrap();
}

#[cfg(unix)]
#[test]
fn saving_keeps_permissions_and_links() {
    use std::os::unix::fs::PermissionsExt;
    let dir = folder("links");
    let (script, link) = (dir.join("deploy.sh"), dir.join("link.sh"));
    std::fs::write(&script, "echo").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o750)).unwrap();
    std::os::unix::fs::symlink(&script, &link).unwrap();
    let mut b = TextBuffer::load_file(&link).unwrap();
    b.insert_at(0, "#!/bin/sh\n", Cursor::default());
    b.save_file(&link).unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(std::fs::metadata(&script).unwrap().permissions().mode() & 0o777, 0o750);
    assert_eq!(std::fs::read_to_string(&script).unwrap(), "#!/bin/sh\necho");
}

#[test]
fn regex_replacements_take_captures_and_escapes() {
    let mut b = TextBuffer::from_str("a=1 b=2");
    replace_all_in_buffer(&mut b, r"(\w+)=(\w+)", r"\2=\1\n", true, true, Cursor::default()).unwrap();
    assert_eq!(b.text(), "1=a\n 2=b\n");
    let b = TextBuffer::from_str("x k=v");
    assert_eq!(replacement_at(&b, r"(\w)=(\w)", r"\0|\\2\t\2", true, true, 2), "k=v|\\2\tv");
    assert_eq!(replacement_at(&b, "k", r"\1", true, false, 2), r"\1");
}

#[test]
fn words_longer_than_the_search_window_do_not_crash_completion() {
    let long = "a".repeat(300_000);
    let b = TextBuffer::from_str(&long);
    assert!(b.words_like("aaa", Cursor::new(0, long.len()), false).is_empty());
    assert!(b.words_like("aaa", Cursor::new(0, 0), true).is_empty());
}
