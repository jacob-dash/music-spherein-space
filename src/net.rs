// Outbound requests to addresses a visitor chose (pasted links, cover URLs, redirects) must not
// reach this PC or the home network: only http(s) to public internet addresses.
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

fn public_v4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    !(a.is_loopback() || a.is_private() || a.is_link_local() || a.is_unspecified() || a.is_broadcast()
        || a.is_multicast() || a.is_documentation()
        || o[0] == 0
        || (o[0] == 100 && o[1] & 0xc0 == 64)          // 100.64/10 carrier NAT, Tailscale
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)     // 192.0.0/24
        || (o[0] == 198 && o[1] & 0xfe == 18)          // 198.18/15 benchmarking
        || o[0] >= 240)
}

pub fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => public_v4(a),
        IpAddr::V6(a) => {
            if let Some(v4) = a.to_ipv4_mapped() {
                return public_v4(v4);
            }
            let s = a.segments();
            if s[0] == 0x64 && s[1] == 0xff9b && s[2] == 1 {
                return false;                                // 64:ff9b:1::/48 local-use NAT64
            }
            if s[0] == 0x2002 {
                // 6to4: the next 32 bits are an IPv4 address
                return public_v4(Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8));
            }
            if s[0] == 0x2001 && s[1] == 0 {
                return false;                                // Teredo tunnels can end anywhere
            }
            if s[0] == 0x64 && s[1] == 0xff9b {
                // NAT64: the last 32 bits are an IPv4 address
                return public_v4(Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8));
            }
            !(a.is_loopback() || a.is_unspecified() || a.is_multicast()
                || s[..6] == [0, 0, 0, 0, 0, 0]              // ::/96 IPv4-compatible
                || s[0] & 0xfe00 == 0xfc00                   // fc00::/7 unique local
                || s[0] & 0xffc0 == 0xfe80                   // fe80::/10 link local
                || s[0] & 0xffc0 == 0xfec0                   // fec0::/10 site local
                || (s[0] == 0x2001 && s[1] == 0xdb8))        // documentation
        }
    }
}

const NOT_PUBLIC: &str = "that address is not on the public internet";

/// An http(s) URL whose host is not an obviously local name or a non-public IP literal.
/// (The URL parser has already turned forms like 0x7f.1 or 2130706433 into dotted IPv4.)
pub fn check_url(raw: &str) -> Result<reqwest::Url, String> {
    let u = reqwest::Url::parse(raw.trim()).map_err(|_| "that is not a valid link".to_string())?;
    if u.scheme() != "https" && u.scheme() != "http" {
        return Err("paste a link that starts with https://".into());
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Err("links with a user name or password are not accepted".into());
    }
    let host = u.host_str().ok_or("that link has no host")?.trim_end_matches('.').to_lowercase();
    match host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        Ok(ip) => {
            if !public_ip(ip) {
                return Err(NOT_PUBLIC.into());
            }
        }
        Err(_) => {
            let local = !host.contains('.')
                || host == "localhost"
                || [".localhost", ".local", ".internal", ".lan", ".home", ".home.arpa", ".intranet", ".corp"].iter().any(|s| host.ends_with(s));
            if local {
                return Err(NOT_PUBLIC.into());
            }
        }
    }
    Ok(u)
}

/// The sites a pasted link may name (for everyone, owner included): the music sites this app is
/// for. Anything else would make yt-dlp fetch an arbitrary page from this PC's address.
const SOURCES: &[&str] = &["youtube.com", "youtu.be", "soundcloud.com", "bandcamp.com", "spotify.com", "deezer.com"];

/// A link to one of SOURCES (the host itself or a subdomain), over https or http.
pub fn check_source(raw: &str) -> Result<(), String> {
    let u = check_url(raw)?;
    let host = u.host_str().unwrap_or_default().trim_end_matches('.').to_lowercase();
    if SOURCES.iter().any(|s| host == *s || host.ends_with(&format!(".{s}"))) {
        Ok(())
    } else {
        Err("only YouTube, YouTube Music, SoundCloud, Bandcamp, Spotify and Deezer links can be downloaded".into())
    }
}

/// `check_url`, and every address the host name resolves to is public. Used before a link goes
/// to yt-dlp, which does its own name lookups.
pub async fn check_public(raw: &str) -> Result<reqwest::Url, String> {
    let u = check_url(raw)?;
    let host = u.host_str().unwrap_or_default().to_string();
    if host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>().is_ok() {
        return Ok(u);
    }
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), u.port_or_known_default().unwrap_or(443)))
        .await
        .map_err(|_| format!("could not find {host}"))?
        .collect();
    if addrs.is_empty() || !addrs.iter().all(|a| public_ip(a.ip())) {
        return Err(NOT_PUBLIC.into());
    }
    Ok(u)
}

/// The server's own HTTP client resolves names through this: non-public addresses are dropped,
/// so a name that points at this PC (or is re-pointed between check and use) cannot be reached.
pub struct PublicDns;
impl reqwest::dns::Resolve for PublicDns {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        Box::pin(async move {
            let found = tokio::net::lookup_host((name.as_str(), 0)).await;
            let addrs: Vec<SocketAddr> = match found {
                Ok(a) => a.filter(|a| public_ip(a.ip())).collect(),
                Err(e) => return Err(Box::new(e) as Box<dyn std::error::Error + Send + Sync>),
            };
            if addrs.is_empty() {
                return Err(NOT_PUBLIC.into());
            }
            Ok(Box::new(addrs.into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// A response body read up to `max` bytes (after decompression); more is an error, so a remote
/// server can't make this one buffer whatever it likes.
pub async fn body_capped(mut r: reqwest::Response, max: usize) -> Result<Vec<u8>, String> {
    if r.content_length().is_some_and(|n| n > max as u64) {
        return Err("the answer was too large".into());
    }
    let mut out = Vec::new();
    while let Some(c) = r.chunk().await.map_err(|e| e.to_string())? {
        if out.len() + c.len() > max {
            return Err("the answer was too large".into());
        }
        out.extend_from_slice(&c);
    }
    Ok(out)
}

/// Redirects are followed only to URLs that pass `check_url` (IP literals skip the resolver).
pub fn redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|a| {
        if a.previous().len() > 8 {
            return a.error("too many redirects");
        }
        match check_url(a.url().as_str()) {
            Ok(_) => a.follow(),
            Err(e) => a.error(e),
        }
    })
}

// ------------------------------------------------------------- the proxy ----
// yt-dlp makes its own requests and follows its own redirects, so checking the pasted link is not
// enough: a public page could redirect to http://127.0.0.1:8700/. Every yt-dlp request therefore
// goes through this proxy (127.0.0.1, a free port), which resolves each name itself and connects
// only to public addresses. HTTPS is a CONNECT tunnel; plain HTTP is forwarded one request per
// connection.
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

async fn connect_public(host: &str, port: u16) -> Result<TcpStream, String> {
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let addrs: Vec<SocketAddr> = match host.parse::<IpAddr>() {
        Ok(ip) => vec![SocketAddr::new(ip, port)],
        Err(_) => tokio::net::lookup_host((host, port)).await.map_err(|e| e.to_string())?.collect(),
    };
    let ok: Vec<SocketAddr> = addrs.into_iter().filter(|a| public_ip(a.ip())).collect();
    if ok.is_empty() {
        return Err(NOT_PUBLIC.into());
    }
    let mut last = String::new();
    for a in ok {
        match tokio::time::timeout(std::time::Duration::from_secs(15), TcpStream::connect(a)).await {
            Ok(Ok(s)) => return Ok(s),
            Ok(Err(e)) => last = e.to_string(),
            Err(_) => last = "timed out".into(),
        }
    }
    Err(last)
}

/// "host:port" / "[v6]:port" -> (host, port)
fn split_host_port(s: &str, default: u16) -> Option<(String, u16)> {
    if let Some(rest) = s.strip_prefix('[') {
        let (h, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') { Some(p) => p.parse().ok()?, None => default };
        return Some((h.to_string(), port));
    }
    match s.rsplit_once(':') {
        Some((h, p)) if !h.contains(':') => Some((h.to_string(), p.parse().ok()?)),
        _ => Some((s.to_string(), default)),
    }
}

async fn proxy_conn(mut client: TcpStream) -> Result<(), String> {
    // Read the request head (at most 64 KiB).
    let mut buf = Vec::with_capacity(4096);
    let head_end = loop {
        let mut chunk = [0u8; 4096];
        let n = tokio::time::timeout(std::time::Duration::from_secs(30), client.read(&mut chunk))
            .await.map_err(|_| "timeout")?.map_err(|e| e.to_string())?;
        if n == 0 { return Ok(()); }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
        if buf.len() > 64 << 10 { return Err("request head too large".into()); }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let (method, target, version) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or("HTTP/1.1"));
    let refuse = |code: &str| format!("HTTP/1.1 {code}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");

    if method.eq_ignore_ascii_case("CONNECT") {
        let Some((host, port)) = split_host_port(target, 443) else {
            let _ = client.write_all(refuse("400 Bad Request").as_bytes()).await;
            return Ok(());
        };
        let mut up = match connect_public(&host, port).await {
            Ok(s) => s,
            Err(_) => { let _ = client.write_all(refuse("403 Forbidden").as_bytes()).await; return Ok(()); }
        };
        client.write_all(b"HTTP/1.1 200 Connection established\r\n\r\n").await.map_err(|e| e.to_string())?;
        up.write_all(&buf[head_end..]).await.map_err(|e| e.to_string())?;
        let _ = tokio::io::copy_bidirectional(&mut client, &mut up).await;
        return Ok(());
    }

    // Plain HTTP: absolute-form target, rewritten to origin-form, one request, then close.
    let Ok(u) = reqwest::Url::parse(target) else {
        let _ = client.write_all(refuse("400 Bad Request").as_bytes()).await;
        return Ok(());
    };
    if u.scheme() != "http" || check_url(u.as_str()).is_err() {
        let _ = client.write_all(refuse("403 Forbidden").as_bytes()).await;
        return Ok(());
    }
    let host = u.host_str().unwrap_or_default().to_string();
    let port = u.port_or_known_default().unwrap_or(80);
    let mut up = match connect_public(&host, port).await {
        Ok(s) => s,
        Err(_) => { let _ = client.write_all(refuse("403 Forbidden").as_bytes()).await; return Ok(()); }
    };
    let path = match u.query() { Some(q) => format!("{}?{q}", u.path()), None => u.path().to_string() };
    let mut out = format!("{method} {path} {version}\r\n");
    for l in lines.filter(|l| !l.is_empty()) {
        let name = l.split(':').next().unwrap_or("").trim().to_ascii_lowercase();
        if !["connection", "proxy-connection", "proxy-authorization", "keep-alive"].contains(&name.as_str()) {
            out.push_str(l);
            out.push_str("\r\n");
        }
    }
    out.push_str("connection: close\r\n\r\n");
    up.write_all(out.as_bytes()).await.map_err(|e| e.to_string())?;
    up.write_all(&buf[head_end..]).await.map_err(|e| e.to_string())?;
    let _ = tokio::io::copy_bidirectional(&mut client, &mut up).await;
    Ok(())
}

/// Starts the proxy and returns its port.
pub async fn start_proxy() -> std::io::Result<u16> {
    let l = TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = l.local_addr()?.port();
    tokio::spawn(async move {
        loop {
            if let Ok((s, peer)) = l.accept().await {
                if peer.ip().is_loopback() {
                    tokio::spawn(async move { let _ = proxy_conn(s).await; });
                }
            }
        }
    });
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_addresses_are_refused() {
        for u in ["http://127.0.0.1:8700/", "http://localhost/", "http://[::1]/", "http://192.168.1.1/", "http://10.0.0.5/x",
            "http://169.254.169.254/latest/meta-data", "http://2130706433/", "http://0x7f.1/", "http://0/", "http://[::ffff:127.0.0.1]/",
            "http://[fd00::1]/", "http://[fe80::1]/", "http://100.100.100.100/", "http://router/", "http://nas.local/", "http://LOCALHOST./",
            "file:///C:/Windows/win.ini", "ftp://example.com/", "javascript:alert(1)", "-o", "--exec=calc", "https://user:pw@example.com/",
            "http://[64:ff9b::7f00:1]/", "http://172.16.0.1/", "http://0.0.0.0:8860/", "http://[2002:7f00:1::]/", "http://[2002:c0a8:101::1]/",
            "http://[2001:0:4136:e378::1]/", "http://[64:ff9b:1::a00:1]/"] {
            assert!(check_url(u).is_err(), "{u} should be refused");
        }
    }

    #[test]
    fn host_port() {
        assert_eq!(split_host_port("example.com:443", 1), Some(("example.com".into(), 443)));
        assert_eq!(split_host_port("[::1]:8700", 1), Some(("::1".into(), 8700)));
        assert_eq!(split_host_port("example.com", 80), Some(("example.com".into(), 80)));
    }

    #[tokio::test]
    async fn proxy_refuses_local_targets() {
        let port = start_proxy().await.unwrap();
        for req in ["CONNECT 127.0.0.1:8860 HTTP/1.1\r\nHost: 127.0.0.1:8860\r\n\r\n",
            "CONNECT localhost:8700 HTTP/1.1\r\n\r\n",
            "CONNECT [::1]:8700 HTTP/1.1\r\n\r\n",
            "GET http://127.0.0.1:8860/api/state HTTP/1.1\r\nHost: 127.0.0.1:8860\r\n\r\n",
            "GET http://192.168.1.1/ HTTP/1.1\r\n\r\n"] {
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(req.as_bytes()).await.unwrap();
            let mut out = String::new();
            s.read_to_string(&mut out).await.unwrap();
            assert!(out.starts_with("HTTP/1.1 403"), "{req:?} -> {out:?}");
        }
    }

    #[test]
    fn only_music_sites_are_sources() {
        for u in ["https://music.youtube.com/watch?v=dQw4w9WgXcQ", "https://www.youtube.com/playlist?list=PL1", "https://youtu.be/dQw4w9WgXcQ",
            "https://soundcloud.com/a/b", "https://on.soundcloud.com/x", "https://artist.bandcamp.com/album/y", "https://open.spotify.com/playlist/abc",
            "https://www.deezer.com/track/1", "https://YOUTUBE.com./watch?v=x"] {
            assert!(check_source(u).is_ok(), "{u} should pass");
        }
        for u in ["https://example.com/a.mp3", "https://evilyoutube.com/x", "https://youtube.com.evil.net/x", "http://93.184.216.34/",
            "https://evil.com/?open.spotify.com/playlist/x", "https://user@youtube.com/", "file:///C:/x", "http://127.0.0.1:8700/"] {
            assert!(check_source(u).is_err(), "{u} should be refused");
        }
    }

    #[test]
    fn public_addresses_pass() {
        for u in ["https://music.youtube.com/watch?v=dQw4w9WgXcQ", "https://soundcloud.com/a/b", "http://93.184.216.34/", "https://[2606:4700::1111]/",
            "https://lh3.googleusercontent.com/abc=w1200-h1200-l90-rj", "https://172.32.0.1/", "https://100.128.0.1/",
            "https://[2002:5db8:d822::1]/", "https://[2001:4860:4860::8888]/"] {
            assert!(check_url(u).is_ok(), "{u} should pass");
        }
    }
}
