//! Web addresses for Load URL and startup loading (Spec 002 research R9, contracts/host-io.md §5).
//! The core parses, resolves, and compares origins; hosts only fetch what the core allows. Only
//! absolute `http` and `https` addresses are accepted. Nothing here touches the network.

use crate::files;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

impl Scheme {
    fn default_port(self) -> u16 {
        match self {
            Self::Http => 80,
            Self::Https => 443,
        }
    }

    fn text(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
        }
    }
}

/// Why an address was refused. The status bar shows a catalog message for each (FR-040).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// Not an absolute `http`/`https` address with a valid authority, or a bad escape.
    Malformed,
    /// An absolute address with a scheme other than `http` or `https`.
    Scheme,
}

/// An absolute `http` or `https` address. The host is lower-cased where it is ASCII, the path has
/// its dot segments removed, and an empty path is `/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    scheme: Scheme,
    host: String,
    port: Option<u16>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

/// The five components of a reference (RFC 3986 §4.1), split but not decoded.
struct Parts<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

fn split(text: &str) -> Parts<'_> {
    let (rest, fragment) = match text.split_once('#') {
        Some((rest, fragment)) => (rest, Some(fragment)),
        None => (text, None),
    };
    let (rest, query) = match rest.split_once('?') {
        Some((rest, query)) => (rest, Some(query)),
        None => (rest, None),
    };
    // A scheme is letters, digits, `+`, `-`, `.` before the first `:`, and no `/` comes first.
    let scheme = rest.split_once(':').and_then(|(scheme, after)| {
        let valid = scheme
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'));
        valid.then_some((scheme, after))
    });
    let (scheme, rest) = match scheme {
        Some((scheme, after)) => (Some(scheme), after),
        None => (None, rest),
    };
    let (authority, path) = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find(['/']).unwrap_or(after.len());
            (Some(&after[..end]), &after[end..])
        }
        None => (None, rest),
    };
    Parts {
        scheme,
        authority,
        path,
        query,
        fragment,
    }
}

impl Url {
    /// Parses an absolute `http` or `https` address.
    pub fn parse(text: &str) -> Result<Self, UrlError> {
        if text.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(UrlError::Malformed);
        }
        let parts = split(text);
        let scheme = match parts.scheme.map(str::to_ascii_lowercase).as_deref() {
            Some("http") => Scheme::Http,
            Some("https") => Scheme::Https,
            Some(_) => return Err(UrlError::Scheme),
            None => return Err(UrlError::Malformed),
        };
        let authority = parts.authority.ok_or(UrlError::Malformed)?;
        let (host, port) = parse_authority(authority)?;
        let path = if parts.path.is_empty() {
            "/".to_owned()
        } else {
            remove_dot_segments(parts.path)
        };
        Ok(Self {
            scheme,
            host,
            port,
            path,
            query: parts.query.map(str::to_owned),
            fragment: parts.fragment.map(str::to_owned),
        })
    }

    /// Resolves `reference` against this address (RFC 3986 §5.2.2). A reference with its own
    /// scheme is parsed as an absolute address.
    pub fn resolve(&self, reference: &str) -> Result<Self, UrlError> {
        let parts = split(reference);
        if parts.scheme.is_some() {
            return Self::parse(reference);
        }
        let scheme_text = self.scheme.text();
        if parts.authority.is_some() {
            return Self::parse(&format!("{scheme_text}:{reference}"));
        }
        let (path, query) = if parts.path.is_empty() {
            (
                self.path.clone(),
                parts
                    .query
                    .map(str::to_owned)
                    .or_else(|| self.query.clone()),
            )
        } else if parts.path.starts_with('/') {
            (
                remove_dot_segments(parts.path),
                parts.query.map(str::to_owned),
            )
        } else {
            let base_dir = self.path.rfind('/').map_or("", |i| &self.path[..=i]);
            (
                remove_dot_segments(&format!("{base_dir}{}", parts.path)),
                parts.query.map(str::to_owned),
            )
        };
        Ok(Self {
            scheme: self.scheme,
            host: self.host.clone(),
            port: self.port,
            path,
            query,
            fragment: parts.fragment.map(str::to_owned),
        })
    }

    /// Two addresses share an origin when scheme, host, and effective port match. A host with
    /// non-ASCII characters never matches (research R9).
    pub fn same_origin(&self, other: &Self) -> bool {
        self.host.is_ascii()
            && other.host.is_ascii()
            && self.scheme == other.scheme
            && self.host == other.host
            && self.effective_port() == other.effective_port()
    }

    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    /// The address as a request target: no fragment, which never leaves the page.
    pub fn without_fragment(&self) -> String {
        let mut text = self.to_string();
        if let Some(fragment) = &self.fragment {
            let cut = text.len() - fragment.len() - 1;
            text.truncate(cut);
        }
        text
    }

    /// The file name a URL's content is known by: its last path segment, percent-decoded.
    /// `workbook` when the path has no segment. Its extension never decides the format.
    pub fn file_name(&self) -> String {
        let segment = self.path.rsplit('/').next().unwrap_or_default();
        if segment.is_empty() {
            return "workbook".to_owned();
        }
        percent_decode(segment).unwrap_or_else(|| segment.to_owned())
    }

    /// The document name a loaded URL gets: `file_name` without its extension (data-model
    /// `Document.name`).
    pub fn document_name(&self) -> String {
        let name = files::document_name(&self.file_name());
        if name.is_empty() {
            "workbook".to_owned()
        } else {
            name
        }
    }

    /// The percent-decoded value of query parameter `key`, if present and decodable.
    pub fn query_param(&self, key: &str) -> Option<String> {
        self.query.as_deref()?.split('&').find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (name == key).then(|| percent_decode(value)).flatten()
        })
    }

    fn effective_port(&self) -> u16 {
        self.port.unwrap_or(self.scheme.default_port())
    }
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}://{}", self.scheme.text(), self.host)?;
        if let Some(port) = self.port {
            write!(f, ":{port}")?;
        }
        write!(f, "{}", self.path)?;
        if let Some(query) = &self.query {
            write!(f, "?{query}")?;
        }
        if let Some(fragment) = &self.fragment {
            write!(f, "#{fragment}")?;
        }
        Ok(())
    }
}

/// Splits `host[:port]`. Userinfo and IPv6 literals are refused: a fetched address never carries
/// credentials, and no status message echoes one.
fn parse_authority(authority: &str) -> Result<(String, Option<u16>), UrlError> {
    if authority.is_empty() || authority.contains(['@', '[', ']']) {
        return Err(UrlError::Malformed);
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => {
            let port: u16 = port.parse().map_err(|_| UrlError::Malformed)?;
            (host, Some(port))
        }
        None => (authority, None),
    };
    if host.is_empty() {
        return Err(UrlError::Malformed);
    }
    Ok((host.to_ascii_lowercase(), port))
}

/// RFC 3986 §5.2.4: removes `.` and `..` segments. Empty segments in the middle are kept.
fn remove_dot_segments(path: &str) -> String {
    let body = path.strip_prefix('/').unwrap_or(path);
    let parts: Vec<&str> = body.split('/').collect();
    let last = parts.len().saturating_sub(1);
    let mut out: Vec<&str> = Vec::new();
    let mut trailing = false;
    for (index, segment) in parts.iter().enumerate() {
        let is_last = index == last;
        match *segment {
            "." => trailing |= is_last,
            ".." => {
                out.pop();
                trailing |= is_last;
            }
            "" if is_last => trailing = true,
            kept => out.push(kept),
        }
    }
    let mut result = format!("/{}", out.join("/"));
    if trailing && !out.is_empty() {
        result.push('/');
    }
    result
}

/// Decodes `%XX` escapes as UTF-8. `None` for a bad escape or bytes that are not UTF-8.
pub fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while let Some(&byte) = bytes.get(index) {
        if byte == b'%' {
            let hex = text.get(index + 1..index + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            index += 3;
        } else {
            out.push(byte);
            index += 1;
        }
    }
    String::from_utf8(out).ok()
}
