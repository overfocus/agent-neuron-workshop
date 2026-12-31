//! What the project's tests may touch when the workshop runs them. Each is a small script in a folder like a card's.
mod common;
use common::*;
use std::path::Path;
use workshop::hold::{Tested, says, test};
use workshop::util::Stop;

struct Card(Dir);
impl Card {
    /// A project, a working copy of it as a card has one, and a file of yours beside them.
    fn new(script: &str) -> Card {
        let d = Dir::new();
        workshop::scripted::repo_with(&d.at("repo"), &[("check.sh", script), ("src/a", "one\n")], "start").unwrap();
        g(&d.at("repo"), &format!("worktree add -q --detach {}", d.at("card").display()));
        d.put("yours/secret", "mine\n");
        std::fs::create_dir_all(d.at("home")).unwrap();
        Card(d)
    }
    fn run(&self) -> Result<Tested, String> {
        test(&self.0.at("home"), &self.0.at("card"), &words("sh check.sh"), &Stop::default())
    }
    fn passes(&self) {
        let t = self.run().unwrap();
        assert!(t.ran.ok, "{}", t.ran.why);
    }
}
fn words(s: &str) -> Vec<String> {
    s.split(' ').map(String::from).collect()
}
/// Not on a computer that cannot hold a program: there the workshop says so.
fn can() -> bool {
    rust_engine::confine::Confine::supported().is_ok()
}

#[test]
fn a_test_works_in_its_folder_as_it_always_did() {
    let c = Card::new(
        "set -e\ngrep -q one src/a; echo made > made; echo x > \"${TMPDIR:-/tmp}/workshop-x\"\n\
         git log --oneline | grep -q start\n\
         mkdir r; cd r; git init -q; git commit -q --allow-empty -m theirs 2>&1; git log 2>&1; cd ..\n\
         echo \"$HOME\" > where\n",
    );
    c.passes();
    assert_eq!(c.0.read("card/made"), "made\n");
    if can() {
        Card::new("set -e; echo x > \"$HOME/x\"; [ -z \"$GH_TOKEN$WORKSHOP\" ]\n").passes(); // held only: else it would be your home
        let own = c.0.read("card/where");
        assert_ne!(own.trim(), std::env::var("HOME").unwrap());
        assert!(!Path::new(own.trim()).exists(), "its home is gone after it");
    }
}

#[test]
fn it_reads_and_writes_no_other_file_until_a_person_says_so() {
    if !can() {
        return;
    }
    let c = Card::new("cat ../yours/secret\n");
    let t = c.run().unwrap();
    assert!(!t.ran.ok && t.refused && !t.ran.why.contains("mine"), "{}", t.ran.why);
    has(&t.ran.why, "only a person can add it, in ");
    let yours = c.0.at("yours").display().to_string();
    c.0.put("home/tests.json", &format!(r#"{{"read": ["{yours}"]}}"#));
    c.passes();

    // Said for every failure, for a program does not always say what it was refused.
    let t = Card::new("exit 3\n").run().unwrap();
    assert!(!t.refused && t.ran.why.contains("held these tests"), "{}", t.ran.why);

    // Reading is not writing, and the project's own history is only read.
    let c = Card::new("echo x > ../yours/new || git update-ref refs/heads/main HEAD || git tag t\n");
    let yours = c.0.at("yours").display().to_string();
    c.0.put("home/tests.json", &format!(r#"{{"read": ["{yours}"]}}"#));
    assert!(!c.run().unwrap().ran.ok);
    assert!(!c.0.at("yours/new").exists());
    c.0.put("home/tests.json", &format!(r#"{{"write": ["{yours}"]}}"#));
    c.passes();

    let c = Card::new("cat ../yours/secret\n");
    c.0.put("home/tests.json", r#"{"off": true}"#);
    c.passes();
    has(&says(&c.0.at("home")).unwrap(), "Tests are not held");
}

#[test]
fn it_reaches_programs_on_this_computer_and_no_other() {
    if !can() {
        return;
    }
    let c = Card::new("exec python3 net.py\n");
    c.0.put(
        "card/net.py",
        "import errno, socket\n\
         s = socket.socket(); s.bind(('127.0.0.1', 0)); s.listen()\n\
         a = socket.create_connection(s.getsockname(), 5); b = s.accept()[0]; a.sendall(b'hi'); assert b.recv(2) == b'hi'\n\
         try:\n    socket.create_connection(('192.0.2.1', 80), 5)\n\
         except OSError as e:\n    assert e.errno in (errno.EPERM, errno.EACCES), e\n\
         else:\n    raise SystemExit('it got out')\n",
    );
    c.passes();
}

#[test]
fn it_cannot_make_the_folder_another_repository() {
    let c = Card::new("echo 'gitdir: /tmp/other' > .git\n");
    let was = c.0.read("card/.git");
    if can() {
        has(&c.run().err().unwrap(), "rewrote .git");
        assert_eq!(c.0.read("card/.git"), was);
    }
    let c = Card::new("mv .git old; mkdir .git\n");
    let was = c.0.read("card/.git");
    if can() {
        has(&c.run().err().unwrap(), "rewrote .git");
        assert_eq!(c.0.read("card/.git"), was);
    }
}

#[test]
fn nothing_it_started_is_left_running() {
    if !can() {
        return;
    }
    let c = Card::new("(sleep 1; echo late > late) >/dev/null 2>&1 &\n");
    c.passes();
    std::thread::sleep(std::time::Duration::from_millis(1600));
    assert!(!c.0.at("card/late").exists());
}

#[test]
fn a_settings_file_that_cannot_be_used_stops_it() {
    let c = Card::new("true\n");
    for (said, why) in [
        ("{", "not JSON"),
        ("[]", "must be an object"),
        (r#"{"reads": []}"#, "not known: reads"),
        (r#"{"off": 1}"#, "true or false"),
        (r#"{"read": "/tmp"}"#, "must be a list"),
        (r#"{"read": ["fonts"]}"#, "begins with / or ~/"),
        (r#"{"write": ["/no/such/folder"]}"#, "/no/such/folder is not there"),
    ] {
        c.0.put("home/tests.json", said);
        has(&c.run().err().unwrap(), why);
        has(&says(&c.0.at("home")).unwrap_err(), why);
    }
}

#[test]
fn tests_that_fail_for_what_they_may_not_touch_are_not_locked() {
    if !can() {
        return;
    }
    let c = Card::new("for t in tests/*.sh; do sh $t || exit 1; done\n");
    c.0.put("card/factory.json", r#"{"test": "sh check.sh"}"#);
    g(&c.0.at("card"), "add -A");
    g(&c.0.at("card"), "commit -q -m project");
    let before = g(&c.0.at("card"), "rev-parse HEAD");
    commit(&c.0.at("card"), &[("tests/new.sh", "cat ../yours/secret\n")], "tests");
    let said = serde_json::json!({"files": ["tests/new.sh"], "command": ["sh", "check.sh"]});
    let why = workshop::lock::problem_with(&c.0.at("home"), &c.0.at("card"), &before, &said, &Stop::default()).unwrap().unwrap();
    has(&why, "for what they may not touch");
}
