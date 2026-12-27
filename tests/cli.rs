//! End-to-end tests of the `rescal` binary against a temporary XDG root.

mod common;

use common::TempRoot;
use std::io::Write;
use std::process::{Command, Output, Stdio};

struct Cli {
    tmp: TempRoot,
}

impl Cli {
    fn new(tag: &str) -> Self {
        let cli = Self {
            tmp: TempRoot::new(tag),
        };
        // Same layout Paths::under() uses, expressed as XDG variables.
        std::fs::create_dir_all(cli.xdg("config")).unwrap();
        cli
    }

    fn xdg(&self, kind: &str) -> std::path::PathBuf {
        self.tmp.root.join("xdg").join(kind)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rescal"));
        cmd.args(args)
            .env("HOME", self.tmp.root.join("home"))
            .env("XDG_CONFIG_HOME", self.xdg("config"))
            .env("XDG_DATA_HOME", self.xdg("data"))
            .env("XDG_STATE_HOME", self.xdg("state"))
            .env("XDG_CACHE_HOME", self.xdg("cache"))
            .env_remove("GOOGLE_CLIENT_ID")
            .env_remove("GOOGLE_CLIENT_SECRET");
        cmd
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn data(&self) -> std::path::PathBuf {
        self.xdg("data").join("rescal")
    }

    fn write_config(&self, toml: &str) {
        let dir = self.xdg("config").join("rescal");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("config.toml"), toml).unwrap();
    }

    fn event_files(&self) -> Vec<std::path::PathBuf> {
        let mut files = Vec::new();
        for cal in std::fs::read_dir(self.data().join("calendars"))
            .unwrap()
            .flatten()
        {
            for f in std::fs::read_dir(cal.path()).unwrap().flatten() {
                files.push(f.path());
            }
        }
        files
    }
}

const TWO_CALENDARS: &str = r#"
default_calendar = "default"

[[calendars]]
id = "default"
name = "Personal"
color = "blue"
type = "local"

[[calendars]]
id = "work"
name = "Work"
color = "green"
type = "local"
"#;

fn uid_from(output: &str) -> String {
    output
        .split("UID: ")
        .nth(1)
        .unwrap()
        .split(']')
        .next()
        .unwrap()
        .to_string()
}

#[test]
fn help_lists_commands_formats_and_providers() {
    let cli = Cli::new("help");
    let out = cli.ok(&["-h"]);
    for needle in [
        "add",
        "list",
        "delete",
        "search",
        "sync",
        "login",
        "calendars",
        "EXAMPLES:",
        "Interactive TUI Mode",
        "Natural Language Event Creation",
        "SUPPORTED TIME FORMATS:",
        "TUI KEYBINDINGS SUMMARY:",
        "login caldav",
    ] {
        assert!(out.contains(needle), "help is missing {:?}", needle);
    }
    let login = cli.ok(&["login", "--help"]);
    assert!(
        login.contains("--client-id")
            && login.contains("--client-secret")
            && login.contains("caldav")
    );
    let caldav = cli.ok(&["login", "caldav", "--help"]);
    assert!(caldav.contains("--password-stdin") && caldav.contains("--user"));
}

#[test]
fn add_list_search_copy_delete() {
    let cli = Cli::new("crud");
    cli.write_config(TWO_CALENDARS);

    let added = cli.ok(&["Team", "Standup", "tomorrow", "at", "10am", "for", "30m"]);
    assert!(added.contains("Added event: \"Team Standup\""), "{}", added);
    assert!(added.contains("(10:00 - 10:30)"));
    assert!(added.contains("[Calendar: default"));
    let uid = uid_from(&added);

    let listed = cli.ok(&["list", "-d", "tomorrow"]);
    assert!(
        listed.contains("  10:00 - 10:30 │ Team Standup"),
        "{}",
        listed
    );

    let found = cli.ok(&["search", "standup"]);
    assert!(found.contains(&uid));

    let copied = cli.ok(&[
        "copy",
        &uid[..8],
        "-d",
        "next",
        "mon",
        "-t",
        "14",
        "-c",
        "work",
    ]);
    assert!(
        copied.contains("Copied event: \"Team Standup\""),
        "{}",
        copied
    );
    assert!(copied.contains("(14:00 - 14:30)"));
    assert!(copied.contains("[Calendar: work"));

    let deleted = cli.ok(&["delete", &uid]);
    assert!(deleted.contains("Deleted event: \"Team Standup\""));
    assert!(!cli.ok(&["search", "standup"]).contains(&uid));
}

#[test]
fn flags_shortcuts_and_validation() {
    let cli = Cli::new("flags");
    cli.write_config(TWO_CALENDARS);

    let out = cli.ok(&["add", "Holiday", "-d", "2026-12-24", "--all-day"]);
    assert!(out.contains("(all day)"), "{}", out);
    assert!(cli.ok(&["list", "-d", "2026-12-24"]).contains("ALL DAY"));

    let out = cli.ok(&[
        "add",
        "Review",
        "-d",
        "2026-12-23",
        "-t",
        "20:30-01:00",
        "-l",
        "Room 4",
    ]);
    assert!(out.contains("(20:30 - 01:00 (+1d))"), "{}", out);

    let out = cli.ok(&["-work", "Client", "call", "2026-12-22", "at", "9"]);
    assert!(out.contains("[Calendar: work"), "{}", out);
    let today_work = cli.ok(&["-work"]);
    assert!(today_work.starts_with("Calendar: work"));

    let bad = cli.run(&["add", "x", "-c", "nope", "-t", "10"]);
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("Unknown calendar 'nope'"));

    let calendars = cli.ok(&["calendars"]);
    assert!(
        calendars.contains("* default") || calendars.contains("*default"),
        "{}",
        calendars
    );
    assert!(calendars.contains("work"));
}

#[test]
fn sync_without_accounts_is_a_friendly_no_op() {
    let cli = Cli::new("sync");
    let out = cli.ok(&["sync"]);
    assert!(out.contains("No remote calendars configured"), "{}", out);
}

#[test]
fn logout_removes_every_credential_and_is_idempotent() {
    let cli = Cli::new("logout");
    cli.ok(&["calendars"]); // creates the directories
    let data = cli.data();
    std::fs::write(data.join("google_credentials.json"), "{}").unwrap();
    std::fs::write(data.join("google_tokens.json"), "{}").unwrap();
    std::fs::write(
        data.join("caldav_credentials.json"),
        r#"{"accounts":{"home":{"password":"x"}}}"#,
    )
    .unwrap();

    let first = cli.ok(&["logout"]);
    assert!(first.contains("Logged out of Google Calendar"));
    assert!(first.contains("CalDAV account 'home'"));
    for f in [
        "google_credentials.json",
        "google_tokens.json",
        "caldav_credentials.json",
    ] {
        assert!(!data.join(f).exists(), "{} should be gone", f);
    }
    assert!(cli.ok(&["logout"]).to_lowercase().contains("not logged in"));
    assert!(
        cli.ok(&["logout", "google"])
            .to_lowercase()
            .contains("not logged in")
    );
}

#[test]
fn logout_remove_deletes_local_data_only_after_confirmation() {
    let cli = Cli::new("remove");
    cli.write_config(TWO_CALENDARS);
    cli.ok(&["Gym", "tomorrow", "at", "7"]);
    cli.ok(&["-work", "Standup", "tomorrow", "at", "9"]);
    std::fs::write(cli.data().join("google_credentials.json"), "{}").unwrap();
    assert_eq!(cli.event_files().len(), 2);

    let mut child = cli
        .command(&["logout", "--remove"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"n\n").unwrap();
    let declined = child.wait_with_output().unwrap();
    assert!(declined.status.success());
    assert!(String::from_utf8_lossy(&declined.stdout).contains("Aborted"));
    assert_eq!(cli.event_files().len(), 2);
    assert!(cli.data().join("google_credentials.json").exists());

    let out = cli.ok(&["logout", "--remove", "--yes"]);
    assert!(out.contains("Removed 2 event file(s)"), "{}", out);
    assert!(cli.event_files().is_empty());
    assert!(!cli.data().join("google_credentials.json").exists());
    assert!(
        cli.xdg("config")
            .join("rescal")
            .join("config.toml")
            .exists(),
        "config is kept"
    );
}
