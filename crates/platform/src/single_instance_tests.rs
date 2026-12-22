use super::single_instance::{claim, claim_with, Claim, Guard, Instance};
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

const CHILD_DIR: &str = "VAIO_INSTANCE_TEST_DIR";
const SOON: Duration = Duration::from_secs(5);
const QUIET: Duration = Duration::from_millis(200);

/// A folder of its own for one test, removed when the test ends.
struct Folder(PathBuf);

impl Folder {
    fn new(label: &str) -> Folder {
        Folder(std::env::temp_dir().join(format!(
            "vaio-instance-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn primary(dir: &Path) -> Instance {
    match claim(dir).unwrap() {
        Claim::Primary(instance) => instance,
        Claim::Secondary => panic!("expected the primary instance"),
    }
}

fn listening(dir: &Path) -> (Guard, Receiver<Option<String>>) {
    let (sender, receiver) = mpsc::channel();
    let guard = primary(dir)
        .listen(move |token| {
            let _ = sender.send(token);
        })
        .unwrap();
    (guard, receiver)
}

fn info(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(dir.join("instance.json")).unwrap()).unwrap()
}

/// Sends one raw request to the listener of `dir` and returns what it answered.
fn send(dir: &Path, request: &str) -> String {
    let port = info(dir)["port"].as_u64().unwrap() as u16;
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(SOON)).unwrap();
    writeln!(stream, "{request}").unwrap();
    let mut answer = String::new();
    let _ = stream.read_to_string(&mut answer);
    answer
}

#[test]
fn second_claim_is_secondary_and_the_first_is_asked_to_show() {
    let folder = Folder::new("second");
    let (_guard, shown) = listening(&folder.0);
    assert!(matches!(claim(&folder.0).unwrap(), Claim::Secondary));
    shown.recv_timeout(SOON).expect("asked to show");
}

#[test]
fn child_process_is_secondary() {
    if let Some(dir) = std::env::var_os(CHILD_DIR) {
        assert!(matches!(claim(Path::new(&dir)).unwrap(), Claim::Secondary));
        println!("child saw the primary");
        return;
    }
    let folder = Folder::new("child");
    let (_guard, shown) = listening(&folder.0);
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "single_instance_tests::child_process_is_secondary",
            "--exact",
            "--nocapture",
        ])
        .env(CHILD_DIR, &folder.0)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("child saw the primary"));
    shown.recv_timeout(SOON).expect("asked to show");
}

#[test]
fn stale_instance_file_without_a_lock_gives_primary() {
    let folder = Folder::new("stale");
    fs::create_dir_all(&folder.0).unwrap();
    fs::write(
        folder.0.join("instance.json"),
        r#"{"port":1,"token":"old","pid":1}"#,
    )
    .unwrap();
    let _instance = primary(&folder.0);
    assert!(!folder.0.join("instance.json").exists());
}

#[test]
fn lock_released_while_waiting_gives_primary() {
    let folder = Folder::new("released");
    // Holds the lock and never listens, like a copy that is exiting.
    let exiting = primary(&folder.0);
    let release = thread::spawn(move || {
        thread::sleep(Duration::from_millis(300));
        drop(exiting);
    });
    let _instance = primary(&folder.0);
    release.join().unwrap();
}

#[test]
fn a_holder_that_never_answers_keeps_the_next_one_secondary() {
    let folder = Folder::new("silent");
    let _holder = primary(&folder.0);
    let claimed = claim_with(&folder.0, QUIET, None).unwrap();
    assert!(matches!(claimed, Claim::Secondary));
}

#[test]
fn request_with_wrong_token_is_ignored() {
    let folder = Folder::new("token");
    let (_guard, shown) = listening(&folder.0);
    assert_eq!(send(&folder.0, r#"{"token":"wrong"}"#), "");
    assert_eq!(send(&folder.0, "{}"), "");
    assert_eq!(send(&folder.0, "not json"), "");
    assert!(shown.recv_timeout(QUIET).is_err());
    let request = serde_json::json!({ "token": info(&folder.0)["token"] });
    assert_eq!(send(&folder.0, &request.to_string()), "ok\n");
    assert_eq!(shown.recv_timeout(SOON).unwrap(), None);
}

#[test]
fn the_activation_token_of_the_second_copy_reaches_on_show() {
    let folder = Folder::new("activation");
    let (_guard, shown) = listening(&folder.0);
    let claimed = claim_with(&folder.0, SOON, Some("wayland-token".into())).unwrap();
    assert!(matches!(claimed, Claim::Secondary));
    assert_eq!(
        shown.recv_timeout(SOON).unwrap().as_deref(),
        Some("wayland-token")
    );
}

#[test]
fn two_directories_are_independent() {
    let (first, second) = (Folder::new("first"), Folder::new("other"));
    let _one = primary(&first.0);
    let _two = primary(&second.0);
}

#[test]
fn dropping_the_guard_releases_the_instance() {
    let folder = Folder::new("drop");
    let (guard, _shown) = listening(&folder.0);
    drop(guard);
    assert!(!folder.0.join("instance.json").exists());
    let _instance = primary(&folder.0);
}

#[cfg(unix)]
#[test]
fn the_instance_file_is_for_the_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let folder = Folder::new("mode");
    let (_guard, _shown) = listening(&folder.0);
    let metadata = fs::metadata(folder.0.join("instance.json")).unwrap();
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
}
