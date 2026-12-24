//! Paths in text and the batch check "inside the folder and exists".

use std::fs;
use std::path::Path;

use claude_code::conversation::{check_paths, path_refs, PathRef};

fn refs(texts: &[&str]) -> Vec<PathRef> {
    texts.iter().map(|text| PathRef { text: (*text).to_string(), range: 0..text.len() }).collect()
}

/// Break (bug): a path missed inside backticks or before punctuation, the trailing `.` or `,` kept
/// in it, a range that does not point at the path, or a candidate invented in plain words. Nothing is checked on disk:
/// `/etc/hosts` and `src/missing.rs` are candidates all the same.
#[test]
fn paths_are_found_in_text_without_checking_the_disk() {
    let text = "See `src/tree/view.rs`, /etc/hosts and src/missing.rs. Also open ../x now.";
    let found = path_refs(text);
    let texts: Vec<&str> = found.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, ["src/tree/view.rs", "/etc/hosts", "src/missing.rs", "../x"]);
    for p in &found {
        assert_eq!(&text[p.range.clone()], p.text, "the range points at the path");
    }
    assert_eq!(path_refs("Nothing to see here, just words."), Vec::<PathRef>::new());
}

/// A folder `proj` with `src/tree/view.rs`, beside `x` (what `../x` names), `proj-evil/f` (a sibling whose name starts
/// like the folder's) and `outside/secret.txt`.
fn world() -> (tempfile::TempDir, std::path::PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let folder = root.join("proj");
    fs::create_dir_all(folder.join("src/tree")).unwrap();
    fs::write(folder.join("src/tree/view.rs"), "x").unwrap();
    fs::write(root.join("x"), "x").unwrap();
    fs::create_dir_all(root.join("proj-evil")).unwrap();
    fs::write(root.join("proj-evil/f"), "x").unwrap();
    fs::create_dir_all(root.join("outside")).unwrap();
    fs::write(root.join("outside/secret.txt"), "x").unwrap();
    (tmp, folder)
}

fn linked(folder: &Path, candidates: &[&str]) -> Vec<Option<String>> {
    let answers = check_paths(folder, &refs(candidates));
    assert_eq!(answers.len(), candidates.len(), "one answer per candidate, in order");
    answers
        .into_iter()
        .map(|a| {
            a.map(|p| match p.canonicalize() {
                Ok(real) => real.strip_prefix(folder).map_or_else(|_| format!("<outside: {}>", real.display()), |r| r.to_string_lossy().into_owned()),
                Err(_) => format!("<missing: {}>", p.display()),
            })
        })
        .collect()
}

/// Break (bug): a link that opens a file outside the project, a missing file linked, a relative path
/// resolved against the wrong base, `..` allowed out, a sibling folder with the same name prefix taken as inside
/// (a string-prefix check), or an existing folder refused.
#[test]
fn only_a_path_inside_the_folder_that_exists_is_a_link() {
    let (tmp, folder) = world();
    let inside_abs = folder.join("src/tree/view.rs").to_string_lossy().into_owned();
    let evil = tmp.path().canonicalize().unwrap().join("proj-evil/f").to_string_lossy().into_owned();
    let answers = linked(
        &folder,
        &["src/tree/view.rs", "/etc/hosts", "src/missing.rs", "../x", &inside_abs, &evil, "src/tree"],
    );
    let want = |s: &str| Some(s.to_string());
    assert_eq!(
        answers,
        [want("src/tree/view.rs"), None, None, None, want("src/tree/view.rs"), None, want("src/tree")]
    );
}

/// Break (bug): a path that resolves through a link out of the folder accepted because its text starts inside;
/// a link that stays inside refused.
#[cfg(unix)]
#[test]
fn a_path_through_a_link_out_of_the_folder_is_not_a_link() {
    let (tmp, folder) = world();
    std::os::unix::fs::symlink(tmp.path().canonicalize().unwrap().join("outside"), folder.join("escape")).unwrap();
    std::os::unix::fs::symlink(folder.join("src/tree/view.rs"), folder.join("alias.rs")).unwrap();
    let answers = linked(&folder, &["escape/secret.txt", "alias.rs"]);
    assert_eq!(answers, [None, Some("src/tree/view.rs".to_string())]);
}
