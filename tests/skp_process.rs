//! The program as the process that reads SketchUp files, by the messages it writes.

use std::io::Read;
use std::process::{Command, Stdio};

/// Kinds and contents of what it says about the file, and its exit code.
fn read(path: &str) -> (Vec<(char, Vec<u8>)>, Option<i32>) {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sketch-down"));
    let mut child = command.args(["--read-skp", path]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut all = vec![];
    child.stdout.take().unwrap().read_to_end(&mut all).unwrap();
    let (mut out, mut rest) = (vec![], &all[..]);
    while let Some((head, tail)) = rest.split_at_checked(9) {
        let n = u64::from_le_bytes(head[1..].try_into().unwrap()) as usize;
        out.push((head[0] as char, tail[..n].to_vec()));
        rest = &tail[n..];
    }
    assert!(rest.is_empty());
    (out, child.wait().unwrap().code())
}

#[test]
fn a_file_is_answered_with_a_report_and_a_document() {
    let (said, code) = read(concat!(env!("CARGO_MANIFEST_DIR"), "/src/import/skp/samples/groups-2021.skp"));
    let kinds: String = said.iter().map(|m| m.0).filter(|k| *k != 'p').collect();
    assert_eq!((kinds.as_str(), code), ("rd", Some(0)));
    let text = |k| String::from_utf8(said.iter().find(|m| m.0 == k).unwrap().1.clone()).unwrap();
    assert!(text('r').contains("\"components\":3"));
    assert!(text('d').starts_with('{'));
}

#[test]
fn what_is_no_such_file_is_answered_with_trouble() {
    for path in ["/nowhere/at all.skp", concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"), env!("CARGO_MANIFEST_DIR")] {
        let (said, code) = read(path);
        assert_eq!((said.last().map(|m| m.0), code), (Some('t'), Some(0)), "{path}");
    }
}

/// It must not outlive the program that asked.
#[test]
fn it_ends_when_nobody_listens() {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sketch-down"));
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/import/skp/samples/groups-2021.skp");
    let status = command.args(["--read-skp", path]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    assert!(status.is_ok());
}

/// Run with SKP_LARGE_SAMPLE pointing to a local legacy file that exceeded 4 GiB.
#[cfg(target_pointer_width = "64")]
#[test]
#[ignore = "requires a large local SKP and sufficient memory"]
fn large_legacy_model_finishes_in_the_worker() {
    let path = std::env::var("SKP_LARGE_SAMPLE").expect("set SKP_LARGE_SAMPLE to the fixture path");
    let (messages, code) = read(&path);
    assert_eq!(code, Some(0), "SKP reader exited before completing the import");
    let kinds: String = messages.iter().map(|m| m.0).filter(|k| *k != 'p').collect();
    assert_eq!(kinds, "rd");
    assert!(messages.last().unwrap().1.starts_with(b"{"));
}
