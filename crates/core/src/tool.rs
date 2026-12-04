//! Running external tools (`aapt2`) with a timeout and a bounded output.

use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::error::{Error, Result};

/// Per-tool wall-clock timeout.
pub const TOOL_TIMEOUT: Duration = Duration::from_secs(30);

/// Cap on buffered stdout/stderr so a pathological resource table cannot
/// exhaust memory. Anything beyond this is read and discarded.
pub const MAX_TOOL_OUTPUT: usize = 64 * 1024 * 1024;

/// Locates and invokes `aapt2`.
#[derive(Debug, Clone)]
pub struct Toolchain {
    pub aapt2: PathBuf,
    pub timeout: Duration,
}

impl Default for Toolchain {
    fn default() -> Self {
        Self::detect()
    }
}

impl Toolchain {
    /// Resolve `aapt2` from `APK_THUMBNAILER_AAPT2`, then `PATH`, then
    /// `/usr/bin/aapt2`.
    pub fn detect() -> Self {
        let aapt2 = std::env::var_os("APK_THUMBNAILER_AAPT2")
            .map(PathBuf::from)
            .or_else(|| find_in_path("aapt2"))
            .unwrap_or_else(|| PathBuf::from("/usr/bin/aapt2"));
        Self {
            aapt2,
            timeout: TOOL_TIMEOUT,
        }
    }

    /// Run `aapt2 <args>` and return UTF-8 stdout.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        self.run_with_timeout(args, self.timeout)
    }

    fn run_with_timeout(&self, args: &[&str], timeout: Duration) -> Result<String> {
        let mut command = Command::new(&self.aapt2);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Error::Tool(format!("{} not found", self.aapt2.display()))
            } else {
                Error::Io(error)
            }
        })?;

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| Error::Tool("failed to capture stdout".into()))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| Error::Tool("failed to capture stderr".into()))?;
        let stdout_reader = std::thread::spawn(move || read_capped(stdout));
        let stderr_reader = std::thread::spawn(move || read_capped(stderr));

        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() >= timeout => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = stdout_reader.join();
                    let _ = stderr_reader.join();
                    return Err(Error::Tool(format!(
                        "{} timed out after {}s",
                        self.aapt2.display(),
                        timeout.as_secs()
                    )));
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(10)),
                Err(error) => return Err(Error::Io(error)),
            }
        };

        let (stdout, _) = join_reader(stdout_reader)?;
        let (stderr, _) = join_reader(stderr_reader)?;
        if !status.success() {
            let code = status.code().unwrap_or(-1);
            let message = String::from_utf8_lossy(&stderr);
            let message: String = message.chars().take(300).collect();
            return Err(Error::Tool(format!(
                "{} failed ({code}): {message}",
                self.aapt2.display()
            )));
        }
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    }
}

fn join_reader(
    handle: std::thread::JoinHandle<std::io::Result<(Vec<u8>, bool)>>,
) -> Result<(Vec<u8>, bool)> {
    handle
        .join()
        .map_err(|_| Error::Tool("output reader panicked".into()))?
        .map_err(Error::Io)
}

fn read_capped<R: Read>(mut reader: R) -> std::io::Result<(Vec<u8>, bool)> {
    let mut output = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    let mut truncated = false;
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        if output.len() < MAX_TOOL_OUTPUT {
            let room = MAX_TOOL_OUTPUT - output.len();
            let take = room.min(read);
            output.extend_from_slice(&buffer[..take]);
            if take < read {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    Ok((output, truncated))
}

/// Find an executable in `PATH`.
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_aapt2_on_this_system() {
        let tool = Toolchain::detect();
        assert!(tool.aapt2.is_absolute());
    }

    #[test]
    fn caps_reader_output() {
        let data = vec![b'x'; MAX_TOOL_OUTPUT + 1024];
        let (output, truncated) = read_capped(std::io::Cursor::new(data)).unwrap();
        assert_eq!(output.len(), MAX_TOOL_OUTPUT);
        assert!(truncated);
    }

    #[test]
    fn missing_tool_is_reported() {
        let tool = Toolchain {
            aapt2: PathBuf::from("/nonexistent/aapt2"),
            timeout: Duration::from_secs(1),
        };
        let error = tool.run(&["dump", "badging", "x"]).unwrap_err();
        assert!(error.to_string().contains("not found"));
    }
}
