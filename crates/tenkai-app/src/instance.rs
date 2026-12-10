//! One Tenkai per computer. A second launch forwards its files to the running instance and
//! exits, so Explorer's "Send to" and Finder's "Open With" land in the same Outbox instead of
//! opening a second app that would fight over UDP 53318.
//!
//! macOS uses a Unix socket in the data folder; Windows a named pipe. Both carry the same
//! payload: the sender's working directory, two NULs, then its file paths joined by NUL. No
//! paths means "just show the window", exactly like opening a running app again. Paths that are
//! not valid Unicode lose their bad bytes on the way (the Tauri plugin does the same).
//!
//! `Open With` on macOS arrives as `file://` URLs through GPUI's `on_open_urls`; the handler is
//! registered here so a cold start and a second process feed the same inbox.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, Sender, channel},
};

use gpui::Application;
use tenkai_core::api::transfers::send_args;

/// Something the running app should act on: files to put in the Outbox, or an empty batch that
/// just asks it to show its window.
pub struct Inbox {
    rx: Receiver<Vec<PathBuf>>,
}

impl Inbox {
    pub fn try_recv(&self) -> Option<Vec<PathBuf>> {
        self.rx.try_recv().ok()
    }
}

/// Claim this computer for this process. `None` means another Tenkai is running: it has been
/// handed this launch's files and this process should exit. `Open With` URLs feed the same inbox.
pub fn claim(app: &Application, data_dir: &Path) -> Option<Inbox> {
    let (tx, rx) = channel();
    let urls = tx.clone();
    app.on_open_urls(move |opened| {
        let _ = urls.send(url_paths(&opened));
    });

    let _ = std::fs::create_dir_all(data_dir);
    if forward(data_dir) {
        return None;
    }
    listen(data_dir, tx);
    #[cfg(target_os = "windows")]
    tenkai_core::api::transfers::install_send_to();
    Some(Inbox { rx })
}

/// This process's own `--send` files (`tenkai --send <files…>`, Explorer's Send to).
pub fn own_files() -> Vec<PathBuf> {
    send_args(&std::env::args().collect::<Vec<_>>())
}

/// A batch as it goes over the socket or pipe.
fn pack(files: &[PathBuf]) -> Vec<u8> {
    let cwd = std::env::current_dir().unwrap_or_default();
    let joined = files
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\0");
    format!("{}\0\0{joined}", cwd.to_string_lossy()).into_bytes()
}

/// The reverse; relative paths resolve against the sender's working directory.
fn unpack(bytes: &[u8]) -> Vec<PathBuf> {
    let text = String::from_utf8_lossy(bytes);
    let (cwd, files) = text.split_once("\0\0").unwrap_or(("", text.as_ref()));
    let cwd = PathBuf::from(cwd);
    files
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(|s| cwd.join(s))
        .collect()
}

/// `file:///Users/me/My%20file.txt` → `/Users/me/My file.txt`. Non-file URLs are dropped.
fn url_paths(urls: &[String]) -> Vec<PathBuf> {
    urls.iter().filter_map(|url| file_url_path(url)).collect()
}

fn file_url_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let bytes = percent_decode(rest.as_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
    }
    #[cfg(windows)]
    {
        // file:///C:/Users/… → C:/Users/…
        let text = String::from_utf8_lossy(&bytes);
        let path = text.strip_prefix('/').unwrap_or(text.as_ref());
        Some(PathBuf::from(path))
    }
}

fn percent_decode(bytes: &[u8]) -> Vec<u8> {
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(high << 4 | low);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

#[cfg(unix)]
fn endpoint(data_dir: &Path) -> PathBuf {
    data_dir.join("instance.sock")
}

#[cfg(unix)]
fn forward(data_dir: &Path) -> bool {
    use std::io::Write;
    let Ok(mut stream) = std::os::unix::net::UnixStream::connect(endpoint(data_dir)) else {
        return false;
    };
    let _ = stream.write_all(&pack(&own_files()));
    let _ = stream.flush();
    true
}

#[cfg(unix)]
fn listen(data_dir: &Path, tx: Sender<Vec<PathBuf>>) {
    use std::io::Read;
    let path = endpoint(data_dir);
    // a crashed instance leaves the socket file behind; connecting already said nobody is there
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = std::os::unix::net::UnixListener::bind(&path) else {
        log::warn!("single instance: cannot listen on {}", path.display());
        return;
    };
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut bytes = Vec::new();
            if stream.read_to_end(&mut bytes).is_ok() && tx.send(unpack(&bytes)).is_err() {
                break;
            }
        }
    });
}

#[cfg(target_os = "windows")]
const PIPE: &str = r"\\.\pipe\id.haonlabs.tenkai";

#[cfg(target_os = "windows")]
fn wide(name: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(name)
        .encode_wide()
        .chain(Some(0))
        .collect()
}

#[cfg(target_os = "windows")]
fn forward(_data_dir: &Path) -> bool {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{CreateFileW, FlushFileBuffers, OPEN_EXISTING, WriteFile},
        System::Pipes::WaitNamedPipeW,
    };
    let name = wide(PIPE);
    unsafe {
        let mut handle = CreateFileW(
            name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if handle == INVALID_HANDLE_VALUE {
            // the instance is starting its next pipe instance
            if WaitNamedPipeW(name.as_ptr(), 2000) == 0 {
                return false;
            }
            handle = CreateFileW(
                name.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null_mut(),
            );
            if handle == INVALID_HANDLE_VALUE {
                return false;
            }
        }
        let bytes = pack(&own_files());
        let mut written = 0u32;
        let _ = WriteFile(
            handle,
            bytes.as_ptr(),
            bytes.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        );
        let _ = FlushFileBuffers(handle);
        let _ = CloseHandle(handle);
        true
    }
}

#[cfg(target_os = "windows")]
fn listen(_data_dir: &Path, tx: Sender<Vec<PathBuf>>) {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE},
        Storage::FileSystem::{PIPE_ACCESS_DUPLEX, ReadFile},
        System::Pipes::{
            ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
            PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
        },
    };
    let name = wide(PIPE);
    std::thread::spawn(move || {
        loop {
            unsafe {
                let pipe = CreateNamedPipeW(
                    name.as_ptr(),
                    PIPE_ACCESS_DUPLEX,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    PIPE_UNLIMITED_INSTANCES,
                    64 * 1024,
                    64 * 1024,
                    0,
                    std::ptr::null(),
                );
                if pipe == INVALID_HANDLE_VALUE {
                    log::warn!("single instance: cannot create the named pipe");
                    break;
                }
                // 0 = error; the client may also have connected between create and connect
                if ConnectNamedPipe(pipe, std::ptr::null_mut()) == 0
                    && GetLastError() != ERROR_PIPE_CONNECTED
                {
                    let _ = CloseHandle(pipe);
                    continue;
                }
                let mut bytes = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let mut read = 0u32;
                    if ReadFile(
                        pipe,
                        chunk.as_mut_ptr(),
                        chunk.len() as u32,
                        &mut read,
                        std::ptr::null_mut(),
                    ) == 0
                        || read == 0
                    {
                        break;
                    }
                    bytes.extend_from_slice(&chunk[..read as usize]);
                }
                let _ = DisconnectNamedPipe(pipe);
                let _ = CloseHandle(pipe);
                if tx.send(unpack(&bytes)).is_err() {
                    break;
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_keeps_its_paths_and_working_directory() {
        let files = vec![
            PathBuf::from("relative.txt"),
            PathBuf::from("/tmp/absolute.txt"),
        ];
        let batch = unpack(&pack(&files));
        assert_eq!(batch.len(), 2);
        assert!(
            batch[0].is_absolute(),
            "a relative path resolves against the sender's working directory"
        );
        assert!(batch[0].ends_with("relative.txt"));
        assert_eq!(batch[1], PathBuf::from("/tmp/absolute.txt"));

        assert!(
            unpack(&pack(&[])).is_empty(),
            "an empty batch is just 'show the window'"
        );
    }

    #[test]
    fn open_with_urls_become_paths() {
        let urls = vec![
            "file:///Users/me/My%20file.txt".to_string(),
            "file://localhost/tmp/b".to_string(),
            "https://example.com/c".to_string(),
        ];
        let paths = url_paths(&urls);
        #[cfg(unix)]
        {
            assert_eq!(
                paths,
                vec![
                    PathBuf::from("/Users/me/My file.txt"),
                    PathBuf::from("/tmp/b")
                ]
            );
        }
        #[cfg(windows)]
        {
            assert_eq!(
                paths,
                vec![
                    PathBuf::from("Users/me/My file.txt"),
                    PathBuf::from("tmp/b")
                ]
            );
        }
        let _ = paths;
        assert_eq!(percent_decode(b"a%2Fb%zz%"), b"a/b%zz%");
    }
}
