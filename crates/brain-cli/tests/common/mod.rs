//! Shared setup of the CLI tests: a working directory with a permitted German text source and a
//! config, and the `brain` binary run inside it.

#![allow(dead_code)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

pub const SOURCE: &str = "Vorwort.\n\nEin mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.\n\nNachwort.\n";
pub const QUOTE: &str = "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt.";
pub const PARAGRAPH: &str = "Ein mathematisches Pendel mit der Länge l = 1,00 m und der Masse m = 0,50 kg wird im Schwerefeld mit g = 9,81 m/s² ausgelenkt. Ende.";

/// A working directory with the source, the config and the data directory, removed on drop.
pub struct Workspace(PathBuf);

impl Workspace {
    pub fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "brain-cli-{label}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pendel.txt"), SOURCE).unwrap();
        std::fs::write(
            dir.join("brain.toml"),
            "[settings]\npermitted_sources = [\"pendel.txt\"]\n",
        )
        .unwrap();
        Self(dir)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn proposal(&self, name: &str, quote: &str) -> String {
        let text = format!(
            r#"expert = "Physik"
page = "Pendel"
type = "measured_value"
frame_independent = true

[structured]
subject = {{ kind = "surface", value = "Pendel" }}
property = {{ kind = "term", value = "mass" }}
value = {{ kind = "measure", value = {{ value = 0.5, unit = "kg" }} }}

[[quotes]]
source = "pendel.txt"
text = "{quote}"
language = "de"
"#
        );
        std::fs::write(self.0.join(name), text).unwrap();
        name.to_owned()
    }

    /// Runs `brain --data data --config brain.toml <args>` in the workspace.
    pub fn brain(&self, args: &[&str]) -> Output {
        let mut all = vec!["--data", "data", "--config", "brain.toml"];
        all.extend_from_slice(args);
        self.run(&all)
    }

    /// Runs like [`Workspace::brain`] with `input` on stdin.
    pub fn brain_with_input(&self, args: &[&str], input: &str) -> Output {
        let mut all = vec!["--data", "data", "--config", "brain.toml"];
        all.extend_from_slice(args);
        let mut child = Command::new(env!("CARGO_BIN_EXE_brain"))
            .args(&all)
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }

    pub fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_brain"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }

    pub fn json(&self, args: &[&str]) -> (i32, Value) {
        let mut all = vec!["--json"];
        all.extend_from_slice(args);
        let output = self.brain(&all);
        let stdout = String::from_utf8(output.stdout).unwrap();
        let value = serde_json::from_str(&stdout).unwrap_or_else(|error| {
            panic!(
                "{error}: {stdout} {}",
                String::from_utf8_lossy(&output.stderr)
            )
        });
        (output.status.code().unwrap(), value)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Waits until the system clock shows a later second. Times are stored to the second, and checks
/// recorded within one second are ordered by kind, not by when they were made, so a test that
/// wants the latest check to win starts it in a later second.
pub fn next_second() {
    let second = || {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
    };
    let start = second();
    while second() == start {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

pub fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}
