//! The program the update tests install and run. What it is, "<role> <name> <version>", is given to the compiler, or,
//! where there is none (a PC of the lane), appended to the built file.

const MARKER: &[u8] = b"\nFAKE-SPEC:";

fn appended(own: &std::path::Path) -> String {
    let bytes = std::fs::read(own).unwrap();
    let at = bytes.windows(MARKER.len()).rposition(|window| window == MARKER).unwrap();
    String::from_utf8(bytes[at + MARKER.len()..].to_vec()).unwrap()
}

/// `hold <file>` makes the file and runs on.
fn hold(ready: &str) {
    std::fs::write(ready, "").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(120));
}

fn main() {
    let own = std::env::current_exe().unwrap();
    let spec = option_env!("FAKE_SPEC").map_or_else(|| appended(&own), String::from);
    let [role, name, version] = spec.split(' ').collect::<Vec<_>>()[..] else { panic!("{spec}") };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match (role, &args[..]) {
        (_, ["hold", ready]) => hold(ready),
        // Does not answer while the file `<its own name>.refused` is there.
        ("helper", _) if own.with_extension("refused").exists() => std::process::exit(1),
        ("helper", _) => println!("{name} {version}"),
        // Answers rightly, and leaves the file `<its own name>.ran` behind.
        ("marking", _) => {
            std::fs::write(own.with_extension("ran"), "").unwrap();
            println!("{name} {version}");
        }
        (_, ["--version"]) => println!("{name} {version}"),
        ("broken", _) => std::process::exit(3),
        // With a restart file it does as a new window does.
        (_, [_, restart_file, ..]) => std::fs::remove_file(restart_file).unwrap(),
        _ => panic!("{args:?}"),
    }
}
