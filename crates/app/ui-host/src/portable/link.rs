//! The way to the core on every system but Windows: its Unix domain socket.
//! There is no service here, and the window does not start the core: it waits
//! for one that runs.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use tokio::net::UnixStream;

use super::{Host, Status};
use crate::logging::paths;

/// The connection to the core
pub(super) type Stream = UnixStream;
/// The core's socket
pub(super) type Address = PathBuf;

/// How long to look for a core before the window says that none runs
const CORE_WAIT: Duration = Duration::from_secs(3);
/// Between two looks
const RETRY: Duration = Duration::from_millis(200);

/// The socket of the core that uses this user's settings folder
pub(super) fn address() -> Result<Address, String> {
    Ok(ipc::socket::path(&paths::user_config_dir(), &ipc::instance_suffix()))
}

/// Connects to the core's socket, waiting for a core when none runs
pub(super) async fn connect(host: &Host, socket: &Address) -> Stream {
    let since = Instant::now();
    loop {
        match ipc::socket::connect(socket).await {
            Ok(stream) => return stream,
            // No core, or one that was killed and left its file
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
                if since.elapsed() >= CORE_WAIT {
                    host.set_status(Status::CoreMissing { detail: "Start bluecaster-core from a terminal.".into() });
                }
            }
            // Such as a path that is too long: the error says what to do
            Err(e) => host.set_status(Status::CoreMissing { detail: e.to_string() }),
        }
        tokio::time::sleep(RETRY).await;
    }
}

#[cfg(test)]
mod tests {
    use ipc::{ClientMessage, read_frame, write_frame};
    use serde_json::json;
    use tokio::net::UnixListener;

    use crate::connection::tests_support::block_on;
    use crate::connection::{HostEvent, Status, start_at};

    /// The window's host against a core on a socket: the greeting, a request
    /// with its answer, a core that goes away and comes back, and its goodbye
    #[test]
    fn the_window_reaches_the_core_over_its_socket() {
        // In /tmp: macOS' own temporary folder has a long path
        let dir = std::path::PathBuf::from(format!("/tmp/bc-ui-host-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("run").join("core-test.sock");
        let (host, mut events) = start_at(path.clone());
        let mut until = |wanted: HostEvent| {
            let limit = std::time::Duration::from_secs(20);
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async {
                let found = async { while events.recv().await.expect("the host runs") != wanted {} };
                tokio::time::timeout(limit, found).await.unwrap_or_else(|_| panic!("no {wanted:?}"));
            });
        };
        until(HostEvent::Status(Status::CoreMissing { detail: "Start bluecaster-core from a terminal.".into() }));

        // The core: it answers one request each time it runs, and the second
        // time it says goodbye
        let core = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            rt.block_on(async {
                for run in 0..2 {
                    let (listener, file) = ipc::socket::bind(&path).unwrap();
                    let listener = UnixListener::from_std(listener).unwrap();
                    let mut client = ipc::socket::accept(&listener, file.owner()).await.unwrap();
                    let hello = read_frame::<_, ClientMessage>(&mut client).await.unwrap();
                    assert!(matches!(hello, Some(ClientMessage::Hello { .. })), "{hello:?}");
                    let welcome = json!({ "type": "welcome", "server": format!("test {run}") });
                    write_frame(&mut client, &welcome).await.unwrap();
                    let Some(ClientMessage::Request { id, .. }) = read_frame(&mut client).await.unwrap() else {
                        panic!("a request");
                    };
                    write_frame(&mut client, &json!({ "type": "response", "id": id, "result": run })).await.unwrap();
                    if run == 1 {
                        let bye = json!({ "type": "event", "rev": 1, "event": { "kind": "bye" } });
                        write_frame(&mut client, &bye).await.unwrap();
                    }
                    drop(file);
                }
            });
        });
        for run in 0..2 {
            until(HostEvent::Status(Status::Connected { server: format!("test {run}") }));
            let answer = block_on(host.request("main", "state.snapshot".into(), None)).unwrap();
            assert_eq!(answer.unwrap(), json!(run));
        }
        until(HostEvent::Exit);
        core.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
