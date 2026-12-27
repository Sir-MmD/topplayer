//! The ffmpeg and ffprobe programs. The static release runs itself in their place.

use std::process::Command;

pub fn command(name: &str) -> Command {
    if !cfg!(whole) || !["ffmpeg", "ffprobe"].contains(&name) {
        return crate::system::program(name);
    }
    let mut c = crate::system::program(std::env::current_exe().unwrap_or_else(|_| name.into()));
    c.arg(format!("--run-{name}"));
    c
}

/// When started as one of the programs, be that program and never return.
#[cfg(not(whole))]
pub fn stand_in() {}

/// Every Linux keeps the certificates for secure connections in another place.
#[cfg(all(whole, target_os = "linux"))]
fn find_certificates() {
    const PLACES: &[&str] = &["/etc/ssl/certs/ca-certificates.crt", "/etc/pki/tls/certs/ca-bundle.crt", "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem", "/etc/ssl/ca-bundle.pem", "/etc/ssl/cert.pem"];
    if std::env::var_os("SSL_CERT_FILE").is_none() && let Some(file) = PLACES.iter().find(|p| std::path::Path::new(p).is_file()) {
        // No other thread runs yet.
        unsafe { std::env::set_var("SSL_CERT_FILE", file) };
    }
}

#[cfg(whole)]
pub fn stand_in() {
    #[cfg(target_os = "linux")]
    find_certificates();
    use std::ffi::{CString, c_char, c_int};
    unsafe extern "C" {
        fn ffmpeg_main(count: c_int, args: *mut *mut c_char) -> c_int;
        fn ffprobe_main(count: c_int, args: *mut *mut c_char) -> c_int;
    }
    let run = match std::env::args_os().nth(1).as_deref().and_then(|a| a.to_str()) {
        Some("--run-ffmpeg") => ffmpeg_main,
        Some("--run-ffprobe") => ffprobe_main,
        _ => return,
    };
    // The programs keep and change their arguments, so these stay until the end.
    let mut args: Vec<*mut c_char> = std::env::args_os().skip(1).filter_map(|a| CString::new(a.into_encoded_bytes()).ok()).map(CString::into_raw).collect();
    let count = args.len() as c_int;
    args.push(std::ptr::null_mut());
    std::process::exit(unsafe { run(count, args.leak().as_mut_ptr()) });
}
