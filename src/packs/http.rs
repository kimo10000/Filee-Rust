//! Synchronous WinHTTP on background workers and explicit CLI requests.
use anyhow::{Result, ensure};
use std::{
    ffi::c_void,
    io::{self, Read},
    ptr::{null, null_mut},
};
use windows_sys::{Win32::Networking::WinHttp::*, w};

struct Handle(*mut c_void);

impl Handle {
    fn checked(value: *mut c_void) -> io::Result<Self> {
        if value.is_null() {
            Err(io::Error::last_os_error())
        } else {
            Ok(Self(value))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: every non-null WinHTTP handle is owned by one Handle.
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}

fn check(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

// Fields drop in order. Keep parent handles open until their children close.
pub(crate) struct Response {
    request: Handle,
    _connection: Handle,
    _session: Handle,
}

pub(crate) fn open(path: &str) -> Result<Response> {
    request(w!("github.com"), path)
}

pub(crate) fn latest() -> Result<Response> {
    request(
        w!("api.github.com"),
        "/repos/kimo10000/Rile/releases/latest",
    )
}

fn request(host: *const u16, path: &str) -> Result<Response> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    // SAFETY: all strings are nul terminated and buffers stay alive until
    // each synchronous call returns. Use the system's TLS and proxy settings.
    unsafe {
        let session = Handle::checked(WinHttpOpen(
            w!("Rile Engine Manager"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 15000, 15000, 30000, 45000))?;
        let connection = Handle::checked(WinHttpConnect(session.0, host, 443, 0))?;
        let request = Handle::checked(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        check(WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&raw const policy).cast(),
            size_of_val(&policy) as u32,
        ))?;
        check(WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let mut status = 0u32;
        let mut size = size_of_val(&status) as u32;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut size,
            null_mut(),
        ))?;
        ensure!(status == 200, "GitHub returned HTTP {status}");
        Ok(Response {
            request,
            _connection: connection,
            _session: session,
        })
    }
}

impl Read for Response {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut read = 0u32;
        // SAFETY: the synchronous read is bounded by the writable slice.
        unsafe {
            check(WinHttpReadData(
                self.request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len().min(u32::MAX as usize) as u32,
                &mut read,
            ))?;
        }
        Ok(read as usize)
    }
}

#[test]
fn hosted_https_release_redirect() -> Result<()> {
    if std::env::var("RUNNER_ENVIRONMENT").as_deref() != Ok("github-hosted") {
        return Ok(());
    }
    let mut checksum = String::new();
    open("/kimo10000/Rile/releases/download/v0.4.0/Rile-0.4.0-Windows-x64-Tray.zip.sha256")?
        .take(256)
        .read_to_string(&mut checksum)?;
    assert!(
        checksum.starts_with("041bd02c80ec0234511c5b3e71457eee0b976628f25c36f65ad39df0899362a8")
    );
    Ok(())
}
