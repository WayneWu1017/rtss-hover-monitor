//! Windows named-pipe transport between the UI process and the PawnIO worker.
//!
//! Only compiled on Windows (`#[cfg(windows)]` in `lib.rs`). The server side
//! exposes [`PipeServer`] (single-connection `serve_once` loop), the client
//! side [`PawnIoPipeClient`] performs a blocking fetch of one [`CpuTelemetrySample`]
//! with a fast timeout + cooldown when no server is present, and
//! [`wake_pipe_for_shutdown`] / [`wake_pipe_named`] unblock a pending
//! `ConnectNamedPipe` so a shutdown does not hang on an empty disconnect.

use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    ERROR_BROKEN_PIPE, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_ATTRIBUTE_NORMAL,
    FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, OPEN_EXISTING,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_MESSAGE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_WAIT,
};

/// Default pipe name used to reach the PawnIO telemetry worker.
pub const PIPE_NAME: &str = r"\\.\pipe\HoverMonitorPawnIO";

/// SDDL for the pipe DACL: LocalSystem + Administrators get generic access,
/// authenticated users get read/write so the foreground app can query it.
const PIPE_SDDL: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)";

/// 4-byte request the client writes before the server answers.
const WIRE_REQUEST: &[u8; 4] = b"GET\0";

/// Closes a kernel handle when dropped.
struct HandleGuard {
    handle: HANDLE,
}

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if self.handle != INVALID_HANDLE_VALUE && !self.handle.is_null() {
            unsafe { CloseHandle(self.handle) };
        }
    }
}

/// Server end of the named pipe: creates the pipe and serves one connection
/// at a time by invoking a handler that produces the wire reply.
pub struct PipeServer {
    handle: HANDLE,
}

// HANDLE is a raw kernel object handle; the server is driven from a single
// worker thread and coordination is done via the pipe protocol itself.
unsafe impl Send for PipeServer {}
unsafe impl Sync for PipeServer {}

impl PipeServer {
    /// Creates the server with the default [`PIPE_NAME`].
    pub fn create() -> std::io::Result<Self> {
        Self::create_named(PIPE_NAME)
    }

    /// Creates the server with an explicit pipe name (used by tests).
    pub fn create_named(name: &str) -> std::io::Result<Self> {
        let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let sddl: Vec<u16> = PIPE_SDDL.encode_utf16().chain(std::iter::once(0)).collect();

        let mut security = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: 0,
        };

        let mut sd: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
        let converted = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                std::ptr::null_mut(),
            )
        };

        if converted == 0 || sd.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        security.lpSecurityDescriptor = sd;

        let handle = unsafe {
            CreateNamedPipeW(
                wide.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                64,
                64,
                50,
                &security,
            )
        };

        // The security descriptor copy is only needed for the CreateNamedPipeW
        // call itself; the kernel keeps its own copy.
        if !sd.is_null() {
            unsafe { LocalFree(sd) };
        }

        if handle == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }

        Ok(PipeServer { handle })
    }

    /// Blocks until a client connects, runs `handler` once, writes the
    /// encoded reply, disconnects, and returns. An empty client disconnect
    /// (e.g. a shutdown wake-up connect) completes without running `handler`.
    pub fn serve_once(&self, handler: impl FnOnce() -> crate::PawnIoWireReply) -> std::io::Result<()> {
        let connected = unsafe { ConnectNamedPipe(self.handle, std::ptr::null_mut()) };
        if connected == 0 {
            let err = unsafe { GetLastError() };
            if err == ERROR_NO_DATA || err == ERROR_BROKEN_PIPE {
                // The wake-up client connected and already hung up: reset pipe
                // state so subsequent iterations (if any) stay clean.
                unsafe { DisconnectNamedPipe(self.handle) };
                return Ok(());
            }
            if err != ERROR_PIPE_CONNECTED {
                return Err(std::io::Error::last_os_error());
            }
        }

        // Always disconnect so the next serve_once can accept a new client.
        struct DisconnectGuard(HANDLE);
        impl Drop for DisconnectGuard {
            fn drop(&mut self) {
                unsafe { DisconnectNamedPipe(self.0) };
            }
        }
        let _disconnect = DisconnectGuard(self.handle);

        let mut req = [0u8; 4];
        let mut bytes_read: u32 = 0;
        let ok = unsafe {
            ReadFile(
                self.handle,
                req.as_mut_ptr(),
                4,
                &mut bytes_read,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || bytes_read < 4 {
            // Broken pipe (ERROR_BROKEN_PIPE on a shutdown wake-up) or a short
            // read: the client never sent a request, so nothing to answer.
            return Ok(());
        }

        let reply = handler();
        let buf = reply.encode();
        let mut written: u32 = 0;
        let wrote = unsafe {
            WriteFile(
                self.handle,
                buf.as_ptr(),
                buf.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if wrote == 0 || written as usize != buf.len() {
            return Err(std::io::Error::last_os_error());
        }

        unsafe { FlushFileBuffers(self.handle) };
        Ok(())
    }
}

impl Drop for PipeServer {
    fn drop(&mut self) {
        if self.handle != INVALID_HANDLE_VALUE && !self.handle.is_null() {
            unsafe { CloseHandle(self.handle) };
            self.handle = INVALID_HANDLE_VALUE;
        }
    }
}

/// Connects to the default pipe and immediately disconnects, unblocking a
/// pending [`PipeServer::serve_once`] so the server thread can shut down.
pub fn wake_pipe_for_shutdown() {
    wake_pipe_named(PIPE_NAME);
}

/// Same as [`wake_pipe_for_shutdown`] but for an explicit pipe name.
pub fn wake_pipe_named(name: &str) {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if handle != INVALID_HANDLE_VALUE {
        unsafe { CloseHandle(handle) };
    }
}

/// Client end of the named pipe: fetches one telemetry sample from the
/// worker, with a short connect/read timeout and a cooldown window after a
/// failure so a missing worker is not hammered.
pub struct PawnIoPipeClient {
    cooldown_until: Option<std::time::Instant>,
}

/// Cooldown applied after a failed connect so a missing worker is not hammered.
const COOLDOWN: Duration = Duration::from_secs(5);

impl PawnIoPipeClient {
    pub fn new() -> Self {
        Self { cooldown_until: None }
    }

    /// Fetches one sample from the default [`PIPE_NAME`].
    pub fn fetch(&mut self) -> Option<crate::CpuTelemetrySample> {
        self.fetch_from(PIPE_NAME)
    }

    /// Fetches one sample from an explicit pipe name (used by tests).
    pub fn fetch_from(&mut self, pipe_name: &str) -> Option<crate::CpuTelemetrySample> {
        use crate::protocol::{PawnIoWireReply, WIRE_SIZE};

        if self.cooldown_active() {
            return None;
        }

        let wide: Vec<u16> = pipe_name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut handle = unsafe {
            CreateFileW(
                wide.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                0,
                std::ptr::null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        };

        if handle == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            if err == ERROR_PIPE_BUSY {
                // All instances busy: wait briefly for a free one, then retry once.
                if unsafe { WaitNamedPipeW(wide.as_ptr(), 50) } != 0 {
                    handle = unsafe {
                        CreateFileW(
                            wide.as_ptr(),
                            GENERIC_READ | GENERIC_WRITE,
                            0,
                            std::ptr::null(),
                            OPEN_EXISTING,
                            FILE_ATTRIBUTE_NORMAL,
                            std::ptr::null_mut(),
                        )
                    };
                }
            }

            if handle == INVALID_HANDLE_VALUE {
                self.cooldown_until = Some(Instant::now() + COOLDOWN);
                return None;
            }
        }

        let _guard = HandleGuard { handle };

        let mut written: u32 = 0;
        let wrote = unsafe {
            WriteFile(
                handle,
                WIRE_REQUEST.as_ptr(),
                WIRE_REQUEST.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if wrote == 0 || written as usize != WIRE_REQUEST.len() {
            return None;
        }

        let mut buf = [0u8; WIRE_SIZE];
        let mut bytes_read: u32 = 0;
        let read = unsafe {
            ReadFile(
                handle,
                buf.as_mut_ptr(),
                WIRE_SIZE as u32,
                &mut bytes_read,
                std::ptr::null_mut(),
            )
        };
        if read == 0 || bytes_read as usize != WIRE_SIZE {
            return None;
        }

        let sample = PawnIoWireReply::decode(&buf)?.into_sample()?;
        self.cooldown_until = None;
        Some(sample)
    }

    /// True while the post-failure cooldown window is active; during
    /// cooldown, fetch attempts fail fast without touching the pipe.
    pub fn cooldown_active(&self) -> bool {
        self.cooldown_until
            .is_some_and(|until| Instant::now() < until)
    }
}

impl Default for PawnIoPipeClient {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use crate::{CpuTelemetrySample, CpuVendor, PawnIoWireReply};
    use std::time::{Duration, Instant};

    fn unique_pipe_name(label: &str) -> String {
        format!(r"\\.\pipe\HoverMonitorPawnIO-test-{}-{}", label, std::process::id())
    }

    #[test]
    fn test_pipe_client_missing_server_fast_timeout_and_cooldown() {
        let pipe = unique_pipe_name("missing");

        let mut client = PawnIoPipeClient::new();
        assert!(!client.cooldown_active());

        let start = Instant::now();
        let result = client.fetch_from(&pipe);
        let elapsed = start.elapsed();

        assert!(result.is_none());
        assert!(
            elapsed < Duration::from_millis(100),
            "missing server must fail fast, took {elapsed:?}"
        );
        assert!(client.cooldown_active());

        // Cooldown: second attempt also fails (fast, without reconnecting).
        assert!(client.fetch_from(&pipe).is_none());
    }

    #[test]
    fn test_pipe_server_client_roundtrip() {
        let pipe = unique_pipe_name("roundtrip");
        let server = PipeServer::create_named(&pipe).expect("pipe server creation");

        let server_thread = std::thread::spawn(move || {
            server.serve_once(|| {
                PawnIoWireReply::from_sample(
                    &CpuTelemetrySample {
                        cpu_temp_c: Some(58.0),
                        cpu_power_w: Some(42.5),
                        cpu_clock_mhz: None,
                        vendor: CpuVendor::Intel,
                    },
                    true,
                )
            })
        });

        let sample = PawnIoPipeClient::new()
            .fetch_from(&pipe)
            .expect("round-trip fetch should return a sample");

        assert_eq!(sample.cpu_temp_c, Some(58.0));
        assert_eq!(sample.cpu_power_w, Some(42.5));
        assert_eq!(sample.cpu_clock_mhz, None);
        assert_eq!(sample.vendor, CpuVendor::Intel);

        server_thread.join().expect("server thread").expect("serve_once should succeed");
    }

    #[test]
    fn test_pipe_wake_shutdown_does_not_invoke_handler() {
        let pipe = unique_pipe_name("wake");
        let server = PipeServer::create_named(&pipe).expect("pipe server creation");

        let server_thread = std::thread::spawn(move || {
            server.serve_once(|| panic!("handler must not run on empty disconnect"))
        });

        wake_pipe_named(&pipe);

        server_thread.join().expect("server thread").expect("serve_once should succeed");
    }

    #[test]
    fn test_pipe_server_rejects_duplicate_server_instance() {
        let pipe = unique_pipe_name("dup");
        let _first = PipeServer::create_named(&pipe).expect("first pipe server");

        assert!(
            PipeServer::create_named(&pipe).is_err(),
            "a second server instance on the same pipe name must be rejected"
        );
    }
}
