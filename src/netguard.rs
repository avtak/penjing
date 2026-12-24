//! Fetching a link an agent chose, without letting it reach this computer or its local network.
//!
//! An agent suggests an app by its link (suggest.rs), and penjing reads that link, the pages it leads to and the
//! feeds they name, to draft where updates would come from. A link written by an agent, or by a page it read, could
//! point at the router, a printer or a service on this laptop. So while a suggestion is drafted, every curl penjing
//! runs (apps.rs `cmd`) goes through a small SOCKS proxy started here, in this process. The proxy resolves each name
//! itself and connects only to a public address on port 443 (https). A redirect, a second host or a name that
//! resolves to 192.168.x.x is refused at that point, not only the first link, and there is no gap between the check
//! and the connection (the proxy connects to the very address it checked). TLS stays between curl and the server.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::time::Duration;

/// What the proxy refused during this run, said to the user with the result.
static REFUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Names that only mean something inside a home or office network.
const LOCAL_SUFFIXES: [&str; 10] =
    ["localhost", "local", "localdomain", "internal", "lan", "home", "home.arpa", "corp", "intranet", "private"];

/// A public internet address: not this computer, not a local network, not a range set aside for something else.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => public_v4(v),
        IpAddr::V6(v) => public_v6(v),
    }
}

fn public_v4(v: Ipv4Addr) -> bool {
    let [a, b, c, _] = v.octets();
    !(a == 0                                    // "this network"
        || a == 10                              // private
        || a == 127                             // this computer
        || (a == 100 && (64..128).contains(&b)) // carrier-grade NAT, also used by Tailscale
        || (a == 169 && b == 254)               // link-local
        || (a == 172 && (16..32).contains(&b))  // private
        || (a == 192 && b == 168)               // private
        || (a == 192 && b == 0 && c == 0)       // IETF protocol assignments
        || (a == 192 && b == 0 && c == 2)       // documentation
        || (a == 198 && (b == 18 || b == 19))   // benchmarking
        || (a == 198 && b == 51 && c == 100)    // documentation
        || (a == 203 && b == 0 && c == 113)     // documentation
        || a >= 224) // multicast, reserved, broadcast
}

fn public_v6(v: Ipv6Addr) -> bool {
    let s = v.segments();
    // NAT64 (64:ff9b::/96): an IPv6-only network reaching an IPv4 address; that address decides.
    if s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
        return public_v4(Ipv4Addr::new((s[6] >> 8) as u8, s[6] as u8, (s[7] >> 8) as u8, s[7] as u8));
    }
    // 6to4 (2002::/16) carries an IPv4 address too.
    if s[0] == 0x2002 {
        return public_v4(Ipv4Addr::new((s[1] >> 8) as u8, s[1] as u8, (s[2] >> 8) as u8, s[2] as u8));
    }
    // Only global unicast (2000::/3); IPv4-mapped, loopback, link-local, unique local and multicast are outside it.
    (s[0] & 0xe000) == 0x2000
        && !(s[0] == 0x2001 && s[1] == 0x0db8) // documentation
        && !(s[0] == 0x2001 && s[1] == 0) // Teredo
        && !(s[0] == 0x2001 && s[1] < 0x0200) // other IETF special purpose
}

/// The host of an https link, lowercase: a name with letters (never an address written as numbers), no port, no
/// user. Err says why not, in plain words.
pub fn https_host(link: &str) -> Result<String, String> {
    let rest = link.strip_prefix("https://").ok_or("Only https:// links are accepted.")?;
    // Printable ASCII only: no letters that look like others, no direction marks, nothing a manifest would have to
    // escape. A link with other letters is written with %-escapes, as a browser's address bar copies it.
    if link.len() > 2048 || !link.bytes().all(|b| b.is_ascii_graphic() && b != b'"' && b != b'\\') {
        return Err(
            "That is not a link penjing accepts: too long, or it has spaces, quotes or letters beyond plain ASCII."
                .into(),
        );
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("A link with a user name or password in it is not accepted.".into());
    }
    if authority.contains(':') || authority.contains('[') {
        return Err(
            "A link with a port number or a numeric address is not accepted: give the app's web address.".into()
        );
    }
    let host = authority.trim_end_matches('.').to_ascii_lowercase();
    name_ok(&host)?;
    Ok(host)
}

/// A public-looking name: letters, digits, dots and dashes, a top-level domain of letters, and not a name that
/// only means something inside a local network. Numbers alone ("2130706433", "0x7f.1") can be read as addresses.
fn name_ok(host: &str) -> Result<(), String> {
    if host.is_empty() || host.len() > 253 || !host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
    {
        return Err(format!(
            "{host:?} is not a web address penjing accepts (plain letters, digits, dots and dashes only)."
        ));
    }
    let labels: Vec<&str> = host.split('.').collect();
    let tld = labels.last().copied().unwrap_or("");
    if labels.len() < 2
        || labels.iter().any(|l| l.is_empty() || l.len() > 63)
        || !(tld.bytes().all(|b| b.is_ascii_alphabetic()) || tld.starts_with("xn--"))
    {
        return Err(format!("{host} is not a public web address."));
    }
    if LOCAL_SUFFIXES.iter().any(|s| host == *s || host.ends_with(&format!(".{s}"))) {
        return Err(format!(
            "{host} is a name inside a local network. Penjing does not look at links there for an agent."
        ));
    }
    Ok(())
}

/// The public addresses of `host` on port 443, or why there are none. Every address the name has must be public: a
/// name that also points into a local network is refused as a whole.
pub fn resolve(host: &str) -> Result<Vec<SocketAddr>, String> {
    name_ok(host)?;
    let addrs: Vec<SocketAddr> =
        (host, 443).to_socket_addrs().map_err(|_| format!("Cannot find {host} on the internet."))?.collect();
    if addrs.is_empty() {
        return Err(format!("Cannot find {host} on the internet."));
    }
    if let Some(a) = addrs.iter().find(|a| !is_public(a.ip())) {
        return Err(format!("{host} leads to {}, an address on this computer or a local network.", a.ip()));
    }
    Ok(addrs)
}

/// What the proxy refused so far (and forgets it).
pub fn refused() -> Vec<String> {
    REFUSED.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default()
}

fn refuse(why: String) {
    if let Ok(mut r) = REFUSED.lock()
        && !r.contains(&why)
    {
        r.push(why);
    }
}

/// Starts the proxy on a free port of this computer's loopback and returns its address for curl
/// (`socks5h://127.0.0.1:PORT`: curl hands the name to the proxy, which resolves it). It runs until this process
/// ends.
pub fn start() -> Result<String, String> {
    let l = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|e| format!("cannot start the address check: {e}"))?;
    let port = l.local_addr().map_err(|e| e.to_string())?.port();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = serve(c);
            });
        }
    });
    Ok(format!("socks5h://127.0.0.1:{port}"))
}

/// One SOCKS5 connection (RFC 1928): no authentication, CONNECT only, to port 443 of a public address.
/// The biggest thing looked at behind an agent's link is an archive of 50 MB (apps/archive.rs).
const MOST_PER_CONNECTION: u64 = 60 << 20;

fn serve(mut c: TcpStream) -> std::io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(15)))?;
    let mut head = [0u8; 2];
    c.read_exact(&mut head)?;
    let mut methods = vec![0u8; head[1] as usize];
    c.read_exact(&mut methods)?;
    if head[0] != 5 || !methods.contains(&0) {
        c.write_all(&[5, 0xff])?;
        return Ok(());
    }
    c.write_all(&[5, 0])?;
    let mut req = [0u8; 4];
    c.read_exact(&mut req)?;
    let host = match req[3] {
        1 => {
            let mut a = [0u8; 4];
            c.read_exact(&mut a)?;
            IpAddr::from(a).to_string()
        }
        4 => {
            let mut a = [0u8; 16];
            c.read_exact(&mut a)?;
            IpAddr::from(a).to_string()
        }
        3 => {
            let mut n = [0u8; 1];
            c.read_exact(&mut n)?;
            let mut name = vec![0u8; n[0] as usize];
            c.read_exact(&mut name)?;
            String::from_utf8_lossy(&name).to_ascii_lowercase()
        }
        _ => return reply(&mut c, 8),
    };
    let mut port = [0u8; 2];
    c.read_exact(&mut port)?;
    let port = u16::from_be_bytes(port);
    if req[0] != 5 || req[1] != 1 {
        return reply(&mut c, 7);
    }
    if port != 443 {
        refuse(format!("{host} on port {port} (Penjing only follows https on port 443 here)"));
        return reply(&mut c, 2);
    }
    let addrs = match host.parse::<IpAddr>() {
        Ok(ip) if is_public(ip) => vec![SocketAddr::new(ip, 443)],
        Ok(ip) => {
            refuse(format!("{ip} is an address on this computer or a local network"));
            vec![]
        }
        Err(_) => resolve(&host).unwrap_or_else(|e| {
            refuse(e);
            vec![]
        }),
    };
    if addrs.is_empty() {
        return reply(&mut c, 2);
    }
    let Some(up) = addrs.iter().find_map(|a| TcpStream::connect_timeout(a, Duration::from_secs(15)).ok()) else {
        return reply(&mut c, 4);
    };
    reply(&mut c, 0)?;
    // The longest curl here waits 300 s (an archive to look into); a quiet connection ends after that.
    let idle = Some(Duration::from_secs(330));
    c.set_read_timeout(idle)?;
    up.set_read_timeout(idle)?;
    let (mut c2, up2) = (c.try_clone()?, up.try_clone()?);
    let back = std::thread::spawn(move || {
        // curl's own --max-filesize counts only what a server announces (before curl 8.4), so the limit is here too.
        let most = std::io::copy(&mut up2.take(MOST_PER_CONNECTION), &mut c2);
        let how = if most.is_ok_and(|n| n >= MOST_PER_CONNECTION) { Shutdown::Both } else { Shutdown::Write };
        let _ = c2.shutdown(how);
    });
    let mut up = up;
    let _ = std::io::copy(&mut c, &mut up);
    let _ = up.shutdown(Shutdown::Write);
    let _ = back.join();
    Ok(())
}

fn reply(c: &mut TcpStream, code: u8) -> std::io::Result<()> {
    c.write_all(&[5, code, 0, 1, 0, 0, 0, 0, 0, 0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_public_addresses() {
        for a in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "172.31.9.9",
            "192.168.1.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "192.0.2.5",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "fc00::5",
            "ff02::1",
            "::ffff:192.168.1.1",
            "::ffff:8.8.8.8",
            "64:ff9b::a00:1",
            "2002:c0a8:101::1",
            "2001:db8::1",
        ] {
            assert!(!is_public(a.parse().unwrap()), "{a}");
        }
        for a in [
            "8.8.8.8",
            "140.82.121.4",
            "172.32.0.1",
            "100.128.0.1",
            "2a00:1450:4001:80b::200e",
            "64:ff9b::808:808",
            "2606:4700::1111",
        ] {
            assert!(is_public(a.parse().unwrap()), "{a}");
        }
    }

    #[test]
    fn links_an_agent_may_give() {
        assert_eq!(https_host("https://github.com/owner/app").unwrap(), "github.com");
        assert_eq!(https_host("https://Example.COM./download?x=1").unwrap(), "example.com");
        assert_eq!(https_host("https://xn--bcher-kva.example").unwrap(), "xn--bcher-kva.example");
        for bad in [
            "http://example.com/app",
            "file:///etc/passwd",
            "/home/user/app.rpm",
            "https://localhost/x",
            "https://printer.local/",
            "https://router.lan/",
            "https://nas.home.arpa/",
            "https://x.internal/",
            "https://127.0.0.1/",
            "https://192.168.1.1/",
            "https://2130706433/",
            "https://0x7f.1/",
            "https://[::1]/",
            "https://example.com:8443/",
            "https://user:pw@example.com/",
            "https://example.com/a b",
            "https://example.com/a\"b",
            "https://example.com/a\\b",
            "https://example.com/\u{202e}gpj.exe",
            "https://example.com/caf\u{e9}",
            "https://bücher.example/",
            "https://intranet/",
        ] {
            assert!(https_host(bad).is_err(), "{bad}");
        }
    }

    /// The proxy itself, with no network: an address on this computer, a local name and another port are refused
    /// before any connection is made.
    #[test]
    fn the_proxy_refuses_local_destinations() {
        let p = start().unwrap();
        let port: u16 = p.rsplit(':').next().unwrap().parse().unwrap();
        let ask = |atyp: u8, addr: &[u8], to: u16| -> u8 {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            s.write_all(&[5, 1, 0]).unwrap();
            let mut g = [0u8; 2];
            s.read_exact(&mut g).unwrap();
            assert_eq!(g, [5, 0]);
            let mut req = vec![5, 1, 0, atyp];
            req.extend_from_slice(addr);
            req.extend_from_slice(&to.to_be_bytes());
            s.write_all(&req).unwrap();
            let mut r = [0u8; 10];
            s.read_exact(&mut r).unwrap();
            r[1]
        };
        assert_eq!(ask(1, &[127, 0, 0, 1], 443), 2);
        assert_eq!(ask(1, &[192, 168, 1, 1], 443), 2);
        assert_eq!(ask(4, &Ipv6Addr::LOCALHOST.octets(), 443), 2);
        let name = b"localhost";
        let mut d = vec![name.len() as u8];
        d.extend_from_slice(name);
        assert_eq!(ask(3, &d, 443), 2);
        assert_eq!(ask(1, &[8, 8, 8, 8], 80), 2, "only port 443");
        let r = refused();
        assert!(r.iter().any(|x| x.contains("127.0.0.1")) && r.iter().any(|x| x.contains("localhost")), "{r:?}");
    }
}
