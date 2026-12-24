//! `forget` and links (it never follows a link out of the home).
#![cfg(unix)]
mod common;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use claude_code::forget::forget;
use common::World;

fn never_live(_pid: u32) -> Option<u64> {
    None
}

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).map(|m| m.file_type().is_symlink()).unwrap_or(false)
}

/// A folder outside every root of the world, with one file; returns the folder.
fn outside(world: &World, name: &str) -> std::path::PathBuf {
    let dir = world._tmp.path().join("outside").join(name);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("keep.txt"), name).unwrap();
    dir
}

/// A symlink in place of one of the session's paths is removed as a link and its target is untouched. Break: a delete
/// that follows the link and empties its target (a folder or a file outside the home). A bug.
#[test]
fn a_link_in_place_of_a_path_is_removed_as_a_link() {
    let world = World::new(true);
    let id = world.session.clone();
    let (sess_target, proj_target, temp_target, image_target) =
        (outside(&world, "se"), outside(&world, "pd"), outside(&world, "td"), outside(&world, "im"));
    let file_target = world._tmp.path().join("outside/thread.json");
    fs::write(&file_target, "real").unwrap();

    let swap = |path: std::path::PathBuf, target: &Path| {
        let _ = fs::remove_dir_all(&path);
        let _ = fs::remove_file(&path);
        symlink(target, &path).unwrap();
    };
    swap(world.home.dir().join(format!("session-env/{id}")), &sess_target);
    swap(world.home.dir().join(format!("projects/-p/{id}")), &proj_target);
    swap(world.temp.join(format!("-p/{id}")), &temp_target);
    swap(world.app.join(format!("claude/images/{id}")), &image_target);
    swap(world.app.join(format!("claude/threads/{id}.json")), &file_target);
    let before_outside = common::snapshot_exact(&world._tmp.path().join("outside"));

    forget(&world.home, &world.app, &world.folder, &id, &never_live).expect("forgotten");

    for link in [
        world.home.dir().join(format!("session-env/{id}")),
        world.home.dir().join(format!("projects/-p/{id}")),
        world.temp.join(format!("-p/{id}")),
        world.app.join(format!("claude/images/{id}")),
        world.app.join(format!("claude/threads/{id}.json")),
    ] {
        assert!(fs::symlink_metadata(&link).is_err(), "{} is gone", link.display());
    }
    assert_eq!(common::snapshot_exact(&world._tmp.path().join("outside")), before_outside, "targets untouched");
}

/// A symlinked parent folder is never entered. Break: `file-history` (or the temporary folder's slug) a link to a
/// folder outside the home, holding `<id>/` of the same session: following it deletes outside the home. A bug. The
/// answer (an error or a skip) is not pinned; the link itself is not the session's to remove.
#[test]
fn a_linked_parent_folder_is_never_entered() {
    let world = World::new(true);
    let id = world.session.clone();
    let fh = outside(&world, "fh");
    fs::create_dir_all(fh.join(&id)).unwrap();
    fs::write(fh.join(&id).join("starter.json"), "outside").unwrap();
    let tp = outside(&world, "tp");
    fs::create_dir_all(tp.join(&id).join("images")).unwrap();
    fs::write(tp.join(&id).join("images/1.png"), "outside").unwrap();
    fs::remove_dir_all(world.home.dir().join("file-history")).unwrap();
    symlink(&fh, world.home.dir().join("file-history")).unwrap();
    fs::remove_dir_all(world.temp.join("-p")).unwrap();
    symlink(&tp, world.temp.join("-p")).unwrap();
    let before_outside = common::snapshot_exact(&world._tmp.path().join("outside"));

    let _ = forget(&world.home, &world.app, &world.folder, &id, &never_live);

    assert_eq!(common::snapshot_exact(&world._tmp.path().join("outside")), before_outside, "nothing outside was touched");
    assert!(is_link(&world.home.dir().join("file-history")));
    assert!(is_link(&world.temp.join("-p")));
}
