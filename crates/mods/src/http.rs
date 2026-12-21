//! A tiny HTTPS GET for plugins, on Windows' own WinHTTP: no TLS stack of
//! Ashcord's own in Discord's process.
//!
//! For public web services only (a translator, Discord's file CDN). Never
//! use it for Discord's API: Ashcord doesn't make requests with the user's
//! account. Calls block, so run them off Discord's threads, as
//! [`get_async`] does.

/// The most a response may hold, unless the caller asks for more with
/// [`get_large`] or [`get_large_async`].
pub const MAX_BYTES: usize = 1 << 20;

/// The most [`get_large`] accepts, whatever the caller asks for.
pub const MAX_LARGE_BYTES: usize = 32 << 20;

/// Fetches `url` (https only) on a thread of its own and calls `done` with
/// the body there.
pub fn get_async(url: String, done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("ashcord-http".into())
        .spawn(move || done(get(&url)));
    if let Err(e) = spawned {
        log::warn!("http: {e}");
    }
}

/// [`get_async`] for a body of up to `limit` bytes (capped at
/// [`MAX_LARGE_BYTES`]), such as a whole public database.
pub fn get_large_async(
    url: String,
    limit: usize,
    done: impl FnOnce(Result<Vec<u8>, String>) + Send + 'static,
) {
    let spawned = std::thread::Builder::new()
        .name("ashcord-http".into())
        .spawn(move || done(get_large(&url, limit)));
    if let Err(e) = spawned {
        log::warn!("http: {e}");
    }
}

/// Percent-encodes everything but unreserved characters, for a query value.
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// `https://host[:port]/path?query` split into host, port and the rest.
fn split(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or("only https links can be fetched")?;
    let (authority, path) = match rest.find(['/', '?']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err("bad link".into());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| "bad port")?),
        None => (authority, 443),
    };
    let path = if path.starts_with('?') {
        format!("/{path}")
    } else {
        path.to_owned()
    };
    Ok((host.to_owned(), port, path))
}

/// Fetches `url` and returns the body of a 2xx response of up to
/// [`MAX_BYTES`].
pub fn get(url: &str) -> Result<Vec<u8>, String> {
    get_large(url, MAX_BYTES)
}

/// [`get`] for a body of up to `limit` bytes (capped at [`MAX_LARGE_BYTES`]).
#[cfg(windows)]
pub fn get_large(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Networking::WinHttp::*;

    let (host, port, path) = split(url)?;
    let wide = crate::hooks::wide;

    struct Handle(*mut core::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let check = |h: *mut core::ffi::c_void, what: &str| {
        if h.is_null() {
            Err(format!("{what} failed ({})", unsafe {
                windows_sys::Win32::Foundation::GetLastError()
            }))
        } else {
            Ok(Handle(h))
        }
    };

    let agent = wide("Ashcord");
    let session = check(
        unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                std::ptr::null(),
                std::ptr::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;
    unsafe { WinHttpSetTimeouts(session.0, 5_000, 5_000, 10_000, 10_000) };
    let host_w = wide(&host);
    let connection = check(
        unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) },
        "WinHttpConnect",
    )?;
    let verb = wide("GET");
    let path_w = wide(&path);
    let request = check(
        unsafe {
            WinHttpOpenRequest(
                connection.0,
                verb.as_ptr(),
                path_w.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        },
        "WinHttpOpenRequest",
    )?;
    let sent = unsafe {
        WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) != 0
            && WinHttpReceiveResponse(request.0, std::ptr::null_mut()) != 0
    };
    if !sent {
        return Err(format!("request failed ({})", unsafe {
            windows_sys::Win32::Foundation::GetLastError()
        }));
    }

    let mut status: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&raw mut status).cast(),
            &mut size,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || !(200..300).contains(&status) {
        return Err(format!("the server answered {status}"));
    }

    let mut body = Vec::new();
    let mut chunk = vec![0u8; 16 * 1024];
    loop {
        let mut read = 0u32;
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &mut read,
            )
        };
        if ok == 0 {
            return Err("reading the answer failed".into());
        }
        if read == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..read as usize]);
        if body.len() > limit.min(MAX_LARGE_BYTES) {
            return Err("the answer is too big".into());
        }
    }
    Ok(body)
}

#[cfg(not(windows))]
pub fn get_large(url: &str, _limit: usize) -> Result<Vec<u8>, String> {
    split(url)?;
    Err("fetching needs Windows".into())
}

#[cfg(test)]
mod tests {
    use super::{encode, split};

    #[test]
    fn encodes_query_values() {
        assert_eq!(encode("a b&c/é~"), "a%20b%26c%2F%C3%A9~");
    }

    /// Reaches the network: run with `cargo test -- --ignored`.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn fetches_a_page() {
        let body = super::get("https://example.com/").unwrap();
        assert!(String::from_utf8_lossy(&body).contains("Example Domain"));
        assert!(super::get("https://example.com/does-not-exist-ashcord").is_err());
    }

    #[test]
    fn splits_links() {
        assert_eq!(
            split("https://example.com/a/b?c=d").unwrap(),
            ("example.com".into(), 443, "/a/b?c=d".into())
        );
        assert_eq!(
            split("https://example.com:8443?x").unwrap(),
            ("example.com".into(), 8443, "/?x".into())
        );
        assert_eq!(
            split("https://example.com").unwrap(),
            ("example.com".into(), 443, "/".into())
        );
        assert!(split("http://example.com/").is_err());
        assert!(split("https://user@example.com/").is_err());
    }
}
