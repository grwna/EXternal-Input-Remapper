use std::path::PathBuf;

pub const TRUSTED_ASSET_HOSTS: &[&str] = &[
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

#[cfg(windows)]
const API_HOSTS: &[&str] = &["api.github.com"];
#[cfg(windows)]
const MAX_METADATA_BYTES: usize = 256 * 1024;
#[cfg(windows)]
const MAX_EXE_BYTES: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub exe_name: String,
    pub exe_url: String,
    pub sums_url: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckResult {
    UpToDate { current: String },
    UpdateAvailable(ReleaseInfo),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallOutcome {
    ReplacedNeedsRestart {
        new_exe_path: PathBuf,
        version: String,
    },
    SavedToDataDir {
        saved_path: PathBuf,
        version: String,
    },
}

// Parses strict major.minor.patch with optional leading v/V; rejects prerelease and build suffixes
pub fn parse_semver(s: &str) -> Option<(u64, u64, u64)> {
    let trimmed = s.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let mut parts = stripped.split('.');
    let major = parse_decimal(parts.next()?)?;
    let minor = parse_decimal(parts.next()?)?;
    let patch = parse_decimal(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn parse_decimal(s: &str) -> Option<u64> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse::<u64>().ok()
}

pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    match (parse_semver(current), parse_semver(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => false,
    }
}

pub fn validate_trusted_https_url(
    url: &str,
    allowed_hosts: &[&str],
) -> Result<(String, String), String> {
    let Some(rest) = url.strip_prefix("https://") else {
        return Err(format!("untrusted URL scheme (HTTPS required): {url}"));
    };
    if rest
        .bytes()
        .any(|b| b.is_ascii_control() || b.is_ascii_whitespace())
    {
        return Err("URL contains invalid whitespace or control characters".into());
    }
    let rest = rest.split('#').next().unwrap_or(rest);
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() || authority.contains('@') {
        return Err(format!("invalid URL authority: {url}"));
    }
    let (host, port_opt) = match authority.split_once(':') {
        Some((h, p)) => (h, Some(p)),
        None => (authority, None),
    };
    if let Some(port) = port_opt {
        if port != "443" {
            return Err(format!("disallowed HTTPS port in URL: {url}"));
        }
    }
    let host_lower = host.to_ascii_lowercase();
    if !allowed_hosts.iter().any(|allowed| *allowed == host_lower) {
        return Err(format!("untrusted host '{host_lower}' in URL"));
    }
    Ok((host_lower, path.to_string()))
}

fn is_safe_asset_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains("..")
        && !name.ends_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

fn is_windows_exe_asset(name: &str) -> bool {
    if !is_safe_asset_name(name) {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    lower == "input-remapper.exe"
        || (lower.starts_with("input-remapper-") && lower.ends_with("-x86_64-windows.exe"))
}

// Minimal recursive-descent JSON value used for GitHub release responses
#[derive(Debug, Clone)]
enum JsonVal {
    Null,
    Bool,
    Number,
    Str(String),
    Array(Vec<JsonVal>),
    Object(Vec<(String, JsonVal)>),
}

impl JsonVal {
    fn get(&self, key: &str) -> Option<&JsonVal> {
        let JsonVal::Object(entries) = self else {
            return None;
        };
        entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_array(&self) -> Option<&[JsonVal]> {
        match self {
            JsonVal::Array(items) => Some(items.as_slice()),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    input: &'a str,
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\r' | b'\n' => self.pos += 1,
                _ => break,
            }
        }
    }

    fn parse_root(mut self) -> Result<JsonVal, String> {
        let val = self.parse_value(0)?;
        self.skip_ws();
        if self.pos != self.bytes.len() {
            return Err("unexpected trailing data in JSON".into());
        }
        Ok(val)
    }

    fn parse_value(&mut self, depth: usize) -> Result<JsonVal, String> {
        if depth > 64 {
            return Err("JSON nesting too deep".into());
        }
        self.skip_ws();
        let &b = self
            .bytes
            .get(self.pos)
            .ok_or_else(|| "unexpected end of JSON".to_string())?;
        match b {
            b'"' => Ok(JsonVal::Str(self.parse_string()?)),
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b't' => self.expect_literal(b"true", JsonVal::Bool),
            b'f' => self.expect_literal(b"false", JsonVal::Bool),
            b'n' => self.expect_literal(b"null", JsonVal::Null),
            b'-' | b'0'..=b'9' => {
                self.skip_number()?;
                Ok(JsonVal::Number)
            }
            _ => Err(format!("unexpected JSON byte 0x{b:02X} at {}", self.pos)),
        }
    }

    fn expect_literal(&mut self, lit: &[u8], out: JsonVal) -> Result<JsonVal, String> {
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            Ok(out)
        } else {
            Err("invalid JSON literal".into())
        }
    }

    fn skip_number(&mut self) -> Result<(), String> {
        if self.bytes.get(self.pos) == Some(&b'-') {
            self.pos += 1;
        }
        let start = self.pos;
        while matches!(
            self.bytes.get(self.pos),
            Some(b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
        ) {
            self.pos += 1;
        }
        if self.pos == start {
            return Err("invalid JSON number".into());
        }
        Ok(())
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        if self.pos + 4 > self.bytes.len() {
            return Err("truncated \\u escape in JSON".into());
        }
        let slice = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
            .map_err(|_| "invalid \\u escape in JSON".to_string())?;
        self.pos += 4;
        u16::from_str_radix(slice, 16).map_err(|_| "invalid hex in \\u escape".into())
    }

    fn parse_string(&mut self) -> Result<String, String> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err("expected '\"' in JSON".into());
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let &esc = self
                    .bytes
                    .get(self.pos)
                    .ok_or_else(|| "truncated escape in JSON string".to_string())?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes[self.pos..].starts_with(b"\\u") {
                                self.pos += 2;
                                let low = self.parse_hex4()?;
                                if (0xDC00..=0xDFFF).contains(&low) {
                                    let combined = 0x10000
                                        + (((code as u32 - 0xD800) << 10) | (low as u32 - 0xDC00));
                                    if let Some(ch) = char::from_u32(combined) {
                                        out.push(ch);
                                        continue;
                                    }
                                }
                            }
                            return Err("invalid UTF-16 surrogate pair in JSON".into());
                        }
                        let ch = char::from_u32(code as u32)
                            .ok_or_else(|| "invalid unicode scalar in JSON".to_string())?;
                        out.push(ch);
                    }
                    _ => return Err("invalid escape sequence in JSON string".into()),
                }
            } else if b < 0x80 {
                if b < 0x20 {
                    return Err("unescaped control character in JSON string".into());
                }
                out.push(b as char);
                self.pos += 1;
            } else {
                let ch = self.input[self.pos..]
                    .chars()
                    .next()
                    .ok_or_else(|| "unexpected end of UTF-8 in JSON".to_string())?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err("unterminated JSON string".into())
    }

    fn parse_array(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b']') {
            self.pos += 1;
            return Ok(JsonVal::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    return Ok(JsonVal::Array(items));
                }
                _ => return Err("expected ',' or ']' in JSON array".into()),
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Result<JsonVal, String> {
        self.pos += 1;
        let mut entries = Vec::new();
        self.skip_ws();
        if self.bytes.get(self.pos) == Some(&b'}') {
            self.pos += 1;
            return Ok(JsonVal::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bytes.get(self.pos) != Some(&b':') {
                return Err("expected ':' after JSON object key".into());
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.bytes.get(self.pos) {
                Some(b',') => self.pos += 1,
                Some(b'}') => {
                    self.pos += 1;
                    return Ok(JsonVal::Object(entries));
                }
                _ => return Err("expected ',' or '}' in JSON object".into()),
            }
        }
    }
}

pub fn parse_github_release_json(json: &str) -> Result<ReleaseInfo, String> {
    let root = JsonParser::new(json).parse_root()?;
    let tag_name = root
        .get("tag_name")
        .and_then(JsonVal::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "release JSON missing tag_name".to_string())?
        .to_string();
    let assets = root
        .get("assets")
        .and_then(JsonVal::as_array)
        .ok_or_else(|| "release JSON missing assets array".to_string())?;

    let mut exe_asset: Option<(String, String)> = None;
    let mut sums_url: Option<String> = None;

    for asset in assets {
        let Some(name) = asset.get("name").and_then(JsonVal::as_str) else {
            continue;
        };
        let Some(url) = asset.get("browser_download_url").and_then(JsonVal::as_str) else {
            continue;
        };
        if name.eq_ignore_ascii_case("SHA256SUMS.txt") {
            sums_url = Some(url.to_string());
        } else if exe_asset.is_none() && is_windows_exe_asset(name) {
            exe_asset = Some((name.to_string(), url.to_string()));
        }
    }

    let (exe_name, exe_url) = exe_asset
        .ok_or_else(|| "release does not contain a Windows x86_64 .exe asset".to_string())?;
    let sums_url =
        sums_url.ok_or_else(|| "release is missing required SHA256SUMS.txt asset".to_string())?;

    validate_trusted_https_url(&exe_url, TRUSTED_ASSET_HOSTS)?;
    validate_trusted_https_url(&sums_url, TRUSTED_ASSET_HOSTS)?;

    Ok(ReleaseInfo {
        tag_name,
        exe_name,
        exe_url,
        sums_url,
    })
}

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

fn compress_block(h: &mut [u32; 8], block: &[u8; 64], w: &mut [u32; 64]) {
    for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
        w[i] = u32::from_be_bytes(*word);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = *h;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ ((!e) & g);
        let temp1 = hh
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(SHA256_K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);

        hh = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    h[0] = h[0].wrapping_add(a);
    h[1] = h[1].wrapping_add(b);
    h[2] = h[2].wrapping_add(c);
    h[3] = h[3].wrapping_add(d);
    h[4] = h[4].wrapping_add(e);
    h[5] = h[5].wrapping_add(f);
    h[6] = h[6].wrapping_add(g);
    h[7] = h[7].wrapping_add(hh);
}

// Computes FIPS 180-4 SHA-256 without copying the input buffer
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut w = [0u32; 64];

    let (blocks, rem) = data.as_chunks::<64>();
    for block in blocks {
        compress_block(&mut h, block, &mut w);
    }

    let mut tail = [0u8; 128];
    let rem_len = rem.len();
    tail[..rem_len].copy_from_slice(rem);
    tail[rem_len] = 0x80;
    let bit_len = (data.len() as u64).wrapping_mul(8);
    if rem_len < 56 {
        tail[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let first: &[u8; 64] = tail[..64].try_into().unwrap();
        compress_block(&mut h, first, &mut w);
    } else {
        tail[120..128].copy_from_slice(&bit_len.to_be_bytes());
        let (first, second) = tail.split_at(64);
        compress_block(&mut h, first.try_into().unwrap(), &mut w);
        compress_block(&mut h, second.try_into().unwrap(), &mut w);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write;
        let _ = write!(&mut out, "{word:08x}");
    }
    out
}

fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn parse_sha256sums(contents: &str, asset_name: &str) -> Option<String> {
    for raw_line in contents.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.len() < 66 {
            continue;
        }
        let Some((hex, rest)) = line.split_once([' ', '\t']) else {
            continue;
        };
        if !is_valid_sha256_hex(hex) {
            continue;
        }
        let rest = rest.trim_start_matches([' ', '\t']);
        let name = rest.strip_prefix('*').unwrap_or(rest).trim();
        if name == asset_name {
            return Some(hex.to_ascii_lowercase());
        }
    }
    None
}

pub fn verify_sha256(data: &[u8], expected_hex: &str) -> bool {
    let expected = expected_hex.trim();
    if !is_valid_sha256_hex(expected) {
        return false;
    }
    let actual = sha256_hex(data);
    let expected_lower = expected.to_ascii_lowercase();
    let mut diff = 0u8;
    for (a, b) in actual.bytes().zip(expected_lower.bytes()) {
        diff |= a ^ b;
    }
    diff == 0
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::config::{app_data_dir, probe_dir_writable};
    use crate::constants::{APP_NAME, APP_VERSION, GITHUB_REPO};
    use crate::win32::wide;
    use std::ffi::{c_void, OsString};
    use std::fs::{self, File};
    use std::io::Write;
    use std::mem::size_of;
    use std::path::Path;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Networking::WinHttp::{
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
        WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
        WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_OPTION_SECURE_PROTOCOLS,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE,
    };
    use windows::Win32::System::Threading::{
        CreateProcessW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW,
    };

    const MAX_REDIRECTS: usize = 5;

    struct WinHttpHandle(*mut c_void);

    impl WinHttpHandle {
        fn new(ptr: *mut c_void) -> Option<Self> {
            if ptr.is_null() {
                None
            } else {
                Some(Self(ptr))
            }
        }

        fn as_raw(&self) -> *mut c_void {
            self.0
        }
    }

    impl Drop for WinHttpHandle {
        fn drop(&mut self) {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }

    fn exe_with_suffix(exe: &Path, suffix: &str) -> PathBuf {
        let mut os: OsString = exe.as_os_str().to_os_string();
        os.push(suffix);
        PathBuf::from(os)
    }

    fn query_location_header(hreq: *mut c_void) -> Result<String, String> {
        let mut size = 0u32;
        let _ = unsafe {
            WinHttpQueryHeaders(
                hreq,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                None,
                &mut size,
                std::ptr::null_mut(),
            )
        };
        if size == 0 {
            return Err("redirect response missing Location header".into());
        }
        let words = (size as usize).div_ceil(size_of::<u16>());
        let mut buf = vec![0u16; words];
        unsafe {
            WinHttpQueryHeaders(
                hreq,
                WINHTTP_QUERY_LOCATION,
                PCWSTR::null(),
                Some(buf.as_mut_ptr() as *mut c_void),
                &mut size,
                std::ptr::null_mut(),
            )
            .map_err(|e| format!("WinHttpQueryHeaders(Location) failed: {e}"))?;
        }
        let len = (size as usize) / size_of::<u16>();
        let end = buf[..len.min(buf.len())]
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(len.min(buf.len()));
        Ok(String::from_utf16_lossy(&buf[..end]))
    }

    fn winhttp_get(
        initial_url: &str,
        allowed_hosts: &[&str],
        accept: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, String> {
        let ua = wide(&format!("{APP_NAME}/{APP_VERSION}"));
        let session = unsafe {
            WinHttpHandle::new(WinHttpOpen(
                PCWSTR(ua.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ))
        }
        .ok_or_else(|| "WinHttpOpen failed".to_string())?;

        unsafe {
            let _ = WinHttpSetTimeouts(session.as_raw(), 10_000, 10_000, 15_000, 30_000);
            let tls_12_13 = (WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2
                | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3)
                .to_le_bytes();
            if WinHttpSetOption(
                Some(session.as_raw()),
                WINHTTP_OPTION_SECURE_PROTOCOLS,
                Some(&tls_12_13),
            )
            .is_err()
            {
                let tls_12 = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2.to_le_bytes();
                WinHttpSetOption(
                    Some(session.as_raw()),
                    WINHTTP_OPTION_SECURE_PROTOCOLS,
                    Some(&tls_12),
                )
                .map_err(|e| format!("WinHttpSetOption(secure protocols) failed: {e}"))?;
            }
        }

        let mut current_url = initial_url.to_string();
        let mut hops = 0usize;

        loop {
            let (host, path) = validate_trusted_https_url(&current_url, allowed_hosts)?;
            let host_w = wide(&host);
            let path_w = wide(&path);

            let connect = unsafe {
                WinHttpHandle::new(WinHttpConnect(
                    session.as_raw(),
                    PCWSTR(host_w.as_ptr()),
                    443,
                    0,
                ))
            }
            .ok_or_else(|| format!("WinHttpConnect failed for {host}"))?;

            let req = unsafe {
                WinHttpHandle::new(WinHttpOpenRequest(
                    connect.as_raw(),
                    w!("GET"),
                    PCWSTR(path_w.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    WINHTTP_FLAG_SECURE,
                ))
            }
            .ok_or_else(|| "WinHttpOpenRequest failed".to_string())?;

            unsafe {
                let no_redirect = WINHTTP_OPTION_REDIRECT_POLICY_NEVER.to_le_bytes();
                WinHttpSetOption(
                    Some(req.as_raw()),
                    WINHTTP_OPTION_REDIRECT_POLICY,
                    Some(&no_redirect),
                )
                .map_err(|e| format!("WinHttpSetOption(redirect policy) failed: {e}"))?;

                let accept_hdr: Vec<u16> = format!("Accept: {accept}\r\n").encode_utf16().collect();
                WinHttpAddRequestHeaders(
                    req.as_raw(),
                    &accept_hdr,
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                )
                .map_err(|e| format!("WinHttpAddRequestHeaders failed: {e}"))?;

                WinHttpSendRequest(req.as_raw(), None, None, 0, 0, 0)
                    .map_err(|e| format!("WinHttpSendRequest failed: {e}"))?;
                WinHttpReceiveResponse(req.as_raw(), std::ptr::null_mut())
                    .map_err(|e| format!("WinHttpReceiveResponse failed: {e}"))?;
            }

            let mut status = 0u32;
            let mut status_len = size_of::<u32>() as u32;
            let mut idx = 0u32;
            unsafe {
                WinHttpQueryHeaders(
                    req.as_raw(),
                    WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                    PCWSTR::null(),
                    Some(&mut status as *mut u32 as *mut c_void),
                    &mut status_len,
                    &mut idx,
                )
                .map_err(|e| format!("WinHttpQueryHeaders(status) failed: {e}"))?;
            }

            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                hops += 1;
                if hops > MAX_REDIRECTS {
                    return Err("too many HTTP redirects".into());
                }
                let loc = query_location_header(req.as_raw())?;
                current_url = loc;
                continue;
            }
            if status != 200 {
                return Err(format!("HTTP request failed with status {status}"));
            }

            let mut body = Vec::new();
            loop {
                let mut avail = 0u32;
                unsafe {
                    WinHttpQueryDataAvailable(req.as_raw(), &mut avail)
                        .map_err(|e| format!("WinHttpQueryDataAvailable failed: {e}"))?;
                }
                if avail == 0 {
                    break;
                }
                let chunk_len = avail as usize;
                if body.len().saturating_add(chunk_len) > max_bytes {
                    return Err(format!("response exceeded {max_bytes} byte limit"));
                }
                let start = body.len();
                body.resize(start + chunk_len, 0);
                let mut read = 0u32;
                unsafe {
                    WinHttpReadData(
                        req.as_raw(),
                        body[start..].as_mut_ptr() as *mut c_void,
                        avail,
                        &mut read,
                    )
                    .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
                }
                body.truncate(start + read as usize);
                if read == 0 {
                    break;
                }
            }
            return Ok(body);
        }
    }

    pub fn cleanup_old_binary(wait_for_exit: bool) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let old = exe_with_suffix(&exe, ".old");
        let max_attempts = if wait_for_exit { 20 } else { 1 };
        for attempt in 0..max_attempts {
            if !old.exists() {
                return;
            }
            if fs::remove_file(&old).is_ok() {
                return;
            }
            if attempt + 1 < max_attempts {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        }
    }

    pub fn check_latest_release() -> Result<UpdateCheckResult, String> {
        let url = format!("https://api.github.com/repos/{GITHUB_REPO}/releases/latest");
        let bytes = winhttp_get(
            &url,
            API_HOSTS,
            "application/vnd.github+json",
            MAX_METADATA_BYTES,
        )?;
        let json = String::from_utf8(bytes)
            .map_err(|_| "release response was not valid UTF-8".to_string())?;
        let info = parse_github_release_json(&json)?;
        if is_newer_version(APP_VERSION, &info.tag_name) {
            Ok(UpdateCheckResult::UpdateAvailable(info))
        } else {
            Ok(UpdateCheckResult::UpToDate {
                current: APP_VERSION.to_string(),
            })
        }
    }

    pub fn download_and_verify_update(info: &ReleaseInfo) -> Result<InstallOutcome, String> {
        if !is_safe_asset_name(&info.exe_name) {
            return Err("invalid asset filename".into());
        }
        validate_trusted_https_url(&info.sums_url, TRUSTED_ASSET_HOSTS)?;
        validate_trusted_https_url(&info.exe_url, TRUSTED_ASSET_HOSTS)?;

        let sums_bytes = winhttp_get(
            &info.sums_url,
            TRUSTED_ASSET_HOSTS,
            "application/octet-stream",
            MAX_METADATA_BYTES,
        )?;
        let sums_text = String::from_utf8(sums_bytes)
            .map_err(|_| "SHA256SUMS.txt was not valid UTF-8".to_string())?;
        let expected_hex = parse_sha256sums(&sums_text, &info.exe_name)
            .ok_or_else(|| format!("SHA256SUMS.txt has no valid hash for {}", info.exe_name))?;

        let exe_bytes = winhttp_get(
            &info.exe_url,
            TRUSTED_ASSET_HOSTS,
            "application/octet-stream",
            MAX_EXE_BYTES,
        )?;
        if !verify_sha256(&exe_bytes, &expected_hex) {
            return Err("SHA-256 checksum mismatch; update aborted".into());
        }

        let current_exe =
            std::env::current_exe().map_err(|e| format!("failed to locate current exe: {e}"))?;
        let writable = current_exe.parent().is_some_and(probe_dir_writable);
        if !writable {
            let dir = app_data_dir();
            fs::create_dir_all(&dir)
                .map_err(|e| format!("failed to create data dir {}: {e}", dir.display()))?;
            let dst = dir.join(&info.exe_name);
            let tmp = exe_with_suffix(&dst, ".tmp");
            let write_res = (|| -> Result<(), String> {
                let mut f = File::create(&tmp)
                    .map_err(|e| format!("failed to create {}: {e}", tmp.display()))?;
                f.write_all(&exe_bytes)
                    .map_err(|e| format!("failed to write {}: {e}", tmp.display()))?;
                f.sync_all()
                    .map_err(|e| format!("failed to sync {}: {e}", tmp.display()))?;
                Ok(())
            })();
            if let Err(e) = write_res {
                let _ = fs::remove_file(&tmp);
                return Err(e);
            }
            if let Err(e) = fs::rename(&tmp, &dst) {
                let _ = fs::remove_file(&tmp);
                return Err(format!("failed to finalize {}: {e}", dst.display()));
            }
            return Ok(InstallOutcome::SavedToDataDir {
                saved_path: dst,
                version: info.tag_name.clone(),
            });
        }

        let new_path = exe_with_suffix(&current_exe, ".new");
        let old_path = exe_with_suffix(&current_exe, ".old");
        let write_res = (|| -> Result<(), String> {
            let mut f = File::create(&new_path)
                .map_err(|e| format!("failed to create {}: {e}", new_path.display()))?;
            f.write_all(&exe_bytes)
                .map_err(|e| format!("failed to write {}: {e}", new_path.display()))?;
            f.sync_all()
                .map_err(|e| format!("failed to sync {}: {e}", new_path.display()))?;
            Ok(())
        })();
        if let Err(e) = write_res {
            let _ = fs::remove_file(&new_path);
            return Err(e);
        }

        if old_path.exists() {
            let _ = fs::remove_file(&old_path);
        }
        if let Err(e) = fs::rename(&current_exe, &old_path) {
            let _ = fs::remove_file(&new_path);
            return Err(format!("failed to back up running exe: {e}"));
        }
        if let Err(e) = fs::rename(&new_path, &current_exe) {
            let _ = fs::rename(&old_path, &current_exe);
            let _ = fs::remove_file(&new_path);
            return Err(format!("failed to install updated exe: {e}"));
        }

        Ok(InstallOutcome::ReplacedNeedsRestart {
            new_exe_path: current_exe,
            version: info.tag_name.clone(),
        })
    }

    pub fn spawn_relaunch(exe_path: &Path) -> Result<(), String> {
        use std::os::windows::ffi::OsStrExt;
        let exe_w: Vec<u16> = exe_path.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut cmd_w: Vec<u16> = Vec::with_capacity(exe_w.len() + 20);
        cmd_w.push(b'"' as u16);
        cmd_w.extend(exe_path.as_os_str().encode_wide());
        cmd_w.extend("\" --after-update".encode_utf16());
        cmd_w.push(0);
        let si = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        unsafe {
            CreateProcessW(
                PCWSTR(exe_w.as_ptr()),
                Some(PWSTR(cmd_w.as_mut_ptr())),
                None,
                None,
                false,
                PROCESS_CREATION_FLAGS(0),
                None,
                PCWSTR::null(),
                &si,
                &mut pi,
            )
            .map_err(|e| format!("CreateProcessW failed: {e}"))?;
            let _ = CloseHandle(pi.hThread);
            let _ = CloseHandle(pi.hProcess);
        }
        Ok(())
    }
}

#[cfg(windows)]
pub use win::{
    check_latest_release, cleanup_old_binary, download_and_verify_update, spawn_relaunch,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("0.1.0"), Some((0, 1, 0)));
        assert_eq!(parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_semver("V2.10.4"), Some((2, 10, 4)));
        assert_eq!(parse_semver("v1.2.3-rc.1"), None);
        assert_eq!(parse_semver("1.2.3+build.1"), None);
        assert_eq!(parse_semver("1.2"), None);
        assert_eq!(parse_semver("1.2.3.4"), None);
        assert_eq!(parse_semver("abc"), None);

        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.9.9", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "v0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("0.1.0", "v0.2.0-beta.1"));
    }

    #[test]
    fn parses_valid_github_release_json() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/grwna/input-interceptor-working-title/releases/tag/v0.2.0",
            "body": "Notes with \"quotes\" and unicode \u00e9",
            "assets": [
                {
                    "name": "input-remapper-0.2.0-x86_64-windows.exe",
                    "browser_download_url": "https://github.com/grwna/input-interceptor-working-title/releases/download/v0.2.0/input-remapper-0.2.0-x86_64-windows.exe"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://release-assets.githubusercontent.com/123/SHA256SUMS.txt"
                }
            ]
        }"#;
        let info = parse_github_release_json(json).unwrap();
        assert_eq!(info.tag_name, "v0.2.0");
        assert_eq!(info.exe_name, "input-remapper-0.2.0-x86_64-windows.exe");
        assert!(info.exe_url.starts_with("https://github.com/"));
        assert!(info
            .sums_url
            .starts_with("https://release-assets.githubusercontent.com/"));
    }

    #[test]
    fn rejects_missing_sums_or_untrusted_urls() {
        let missing_sums = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/a/b/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "input-remapper.exe",
                    "browser_download_url": "https://github.com/a/b/releases/download/v0.2.0/input-remapper.exe"
                }
            ]
        }"#;
        assert!(parse_github_release_json(missing_sums).is_err());

        let http_url = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/a/b/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "input-remapper.exe",
                    "browser_download_url": "http://github.com/a/b/input-remapper.exe"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/a/b/SHA256SUMS.txt"
                }
            ]
        }"#;
        assert!(parse_github_release_json(http_url).is_err());

        let evil_host = r#"{
            "tag_name": "v0.2.0",
            "html_url": "https://github.com/a/b/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "input-remapper.exe",
                    "browser_download_url": "https://evil.example/input-remapper.exe"
                },
                {
                    "name": "SHA256SUMS.txt",
                    "browser_download_url": "https://github.com/a/b/SHA256SUMS.txt"
                }
            ]
        }"#;
        assert!(parse_github_release_json(evil_host).is_err());

        assert!(validate_trusted_https_url(
            "https://github.com@evil.example/file",
            TRUSTED_ASSET_HOSTS
        )
        .is_err());
        assert!(
            validate_trusted_https_url("https://github.com:8443/file", TRUSTED_ASSET_HOSTS)
                .is_err()
        );
        assert_eq!(
            validate_trusted_https_url(
                "https://objects.githubusercontent.com/abc/def?sig=1",
                TRUSTED_ASSET_HOSTS
            ),
            Ok((
                "objects.githubusercontent.com".into(),
                "/abc/def?sig=1".into()
            ))
        );
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            sha256_hex(
                b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
            ),
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
        );
        // Padding boundary lengths: 55 (1 block), 56 (2 blocks), 64 (exact chunk), 65 (2 blocks)
        assert_eq!(
            sha256_hex(&[b'a'; 55]),
            "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 56]),
            "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 63]),
            "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 64]),
            "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb"
        );
        assert_eq!(
            sha256_hex(&[b'a'; 65]),
            "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0"
        );
    }

    #[test]
    fn parses_and_verifies_sha256sums() {
        let abc_hex = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let upper = abc_hex.to_ascii_uppercase();
        let sums = format!(
            "0000000000000000000000000000000000000000000000000000000000000000  other.exe\r\n\
             {upper} *input-remapper.exe\r\n"
        );
        let found = parse_sha256sums(&sums, "input-remapper.exe").unwrap();
        assert_eq!(found, abc_hex);
        assert!(verify_sha256(b"abc", &upper));
        assert!(!verify_sha256(b"abd", &found));
        assert!(!verify_sha256(b"abc", "not-a-hash"));
        assert!(parse_sha256sums(&sums, "missing.exe").is_none());
    }

    #[test]
    fn validates_safe_asset_names() {
        assert!(is_safe_asset_name("input-remapper.exe"));
        assert!(is_safe_asset_name(
            "input-remapper-0.2.0-x86_64-windows.exe"
        ));
        assert!(!is_safe_asset_name(""));
        assert!(!is_safe_asset_name("foo..exe"));
        assert!(!is_safe_asset_name("foo."));
        assert!(!is_safe_asset_name("foo:bar.exe"));
        assert!(!is_safe_asset_name("dir/foo.exe"));
        assert!(!is_safe_asset_name("dir\\foo.exe"));
        assert!(!is_safe_asset_name("foo bar.exe"));
    }
}
