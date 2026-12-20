//! A small D-Bus client: the part of the wire protocol a StatusNotifierItem and its menu need, over the session
//! bus's Unix socket, with no library. It writes little-endian messages and reads either byte order.
//!
//! The tests (tests/tray.rs) include this file too, to play the top bar's side.

#![allow(dead_code)] // the tray and the tests each use a part

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

pub const METHOD_CALL: u8 = 1;
pub const METHOD_RETURN: u8 = 2;
pub const ERROR: u8 = 3;
pub const SIGNAL: u8 = 4;
/// Header flag: the caller wants no reply.
pub const NO_REPLY_EXPECTED: u8 = 1;

/// The largest message read: far above anything a menu needs (a GetLayout answer is a few KB), far below what could
/// hurt. A longer one is skipped unread.
const MAX_MESSAGE: usize = 1 << 20;
/// The protocol's own limit: past it the stream cannot be followed.
const PROTOCOL_MAX: usize = 1 << 27;
const MAX_DEPTH: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Byte(u8),
    Bool(bool),
    I16(i16),
    U16(u16),
    I32(i32),
    U32(u32),
    I64(i64),
    U64(u64),
    F64(f64),
    Str(String),
    Path(String),
    Sig(String),
    Variant(Box<Value>),
    /// The element type's signature, and the elements.
    Array(String, Vec<Value>),
    /// `ay`, kept as bytes (an icon's pixels): reading gives this too.
    Bytes(Vec<u8>),
    Struct(Vec<Value>),
    /// One entry of a dictionary (`{kv}`), inside an `Array`.
    Entry(Box<Value>, Box<Value>),
}

impl Value {
    pub fn s(s: impl Into<String>) -> Value {
        Value::Str(s.into())
    }
    pub fn v(v: Value) -> Value {
        Value::Variant(Box::new(v))
    }
    /// `a{sv}` from pairs.
    pub fn dict(pairs: Vec<(&str, Value)>) -> Value {
        Value::Array(
            "{sv}".into(),
            pairs.into_iter().map(|(k, v)| Value::Entry(Box::new(Value::s(k)), Box::new(Value::v(v)))).collect(),
        )
    }

    pub fn signature(&self) -> String {
        match self {
            Value::Byte(_) => "y".into(),
            Value::Bool(_) => "b".into(),
            Value::I16(_) => "n".into(),
            Value::U16(_) => "q".into(),
            Value::I32(_) => "i".into(),
            Value::U32(_) => "u".into(),
            Value::I64(_) => "x".into(),
            Value::U64(_) => "t".into(),
            Value::F64(_) => "d".into(),
            Value::Str(_) => "s".into(),
            Value::Path(_) => "o".into(),
            Value::Sig(_) => "g".into(),
            Value::Variant(_) => "v".into(),
            Value::Array(e, _) => format!("a{e}"),
            Value::Bytes(_) => "ay".into(),
            Value::Struct(f) => format!("({})", f.iter().map(Value::signature).collect::<String>()),
            Value::Entry(k, v) => format!("{{{}{}}}", k.signature(), v.signature()),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) | Value::Path(s) | Value::Sig(s) => Some(s),
            Value::Variant(v) => v.as_str(),
            _ => None,
        }
    }
    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Value::Byte(n) => Some(n.into()),
            Value::I16(n) => Some(n.into()),
            Value::U16(n) => Some(n.into()),
            Value::I32(n) => Some(n.into()),
            Value::U32(n) => Some(n.into()),
            Value::I64(n) => Some(n),
            Value::Variant(ref v) => v.as_i64(),
            _ => None,
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            Value::Variant(v) => v.as_bool(),
            _ => None,
        }
    }
    pub fn items(&self) -> &[Value] {
        match self {
            Value::Array(_, a) | Value::Struct(a) => a,
            Value::Variant(v) => v.items(),
            _ => &[],
        }
    }
    /// In an `a{sv}`: the value under `key`, unwrapped from its variant.
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.items().iter().find_map(|e| match e {
            Value::Entry(k, v) if k.as_str() == Some(key) => Some(match &**v {
                Value::Variant(x) => &**x,
                x => x,
            }),
            _ => None,
        })
    }
}

fn align_of(t: u8) -> usize {
    match t {
        b'y' | b'g' | b'v' => 1,
        b'n' | b'q' => 2,
        b'x' | b't' | b'd' | b'(' | b'{' => 8,
        _ => 4,
    }
}

// ---- writing --------------------------------------------------------------------------------------------------

#[derive(Default)]
struct Enc {
    buf: Vec<u8>,
}

impl Enc {
    fn pad(&mut self, a: usize) {
        while !self.buf.len().is_multiple_of(a) {
            self.buf.push(0);
        }
    }
    fn u32(&mut self, n: u32) {
        self.pad(4);
        self.buf.extend(n.to_le_bytes());
    }
    fn put(&mut self, v: &Value) {
        match v {
            Value::Byte(b) => self.buf.push(*b),
            Value::Bool(b) => self.u32(u32::from(*b)),
            Value::I16(n) => {
                self.pad(2);
                self.buf.extend(n.to_le_bytes());
            }
            Value::U16(n) => {
                self.pad(2);
                self.buf.extend(n.to_le_bytes());
            }
            Value::I32(n) => {
                self.pad(4);
                self.buf.extend(n.to_le_bytes());
            }
            Value::U32(n) => self.u32(*n),
            Value::I64(n) => {
                self.pad(8);
                self.buf.extend(n.to_le_bytes());
            }
            Value::U64(n) => {
                self.pad(8);
                self.buf.extend(n.to_le_bytes());
            }
            Value::F64(n) => {
                self.pad(8);
                self.buf.extend(n.to_le_bytes());
            }
            Value::Str(s) | Value::Path(s) => {
                self.u32(s.len() as u32);
                self.buf.extend(s.as_bytes());
                self.buf.push(0);
            }
            Value::Sig(s) => {
                self.buf.push(s.len() as u8);
                self.buf.extend(s.as_bytes());
                self.buf.push(0);
            }
            Value::Variant(x) => {
                self.put(&Value::Sig(x.signature()));
                self.put(x);
            }
            Value::Array(elem, items) => {
                self.u32(0);
                let at = self.buf.len() - 4;
                self.pad(align_of(elem.as_bytes().first().copied().unwrap_or(b'y')));
                let start = self.buf.len();
                for i in items {
                    self.put(i);
                }
                let n = (self.buf.len() - start) as u32;
                self.buf[at..at + 4].copy_from_slice(&n.to_le_bytes());
            }
            Value::Bytes(b) => {
                self.u32(b.len() as u32);
                self.buf.extend(b);
            }
            Value::Struct(fields) => {
                self.pad(8);
                for f in fields {
                    self.put(f);
                }
            }
            Value::Entry(k, x) => {
                self.pad(8);
                self.put(k);
                self.put(x);
            }
        }
    }
}

/// A message to send. Leave what does not apply empty.
#[derive(Default)]
pub struct Out<'a> {
    pub kind: u8,
    pub flags: u8,
    pub path: &'a str,
    pub interface: &'a str,
    pub member: &'a str,
    pub destination: &'a str,
    pub error: &'a str,
    pub reply_to: Option<u32>,
    pub body: Vec<Value>,
}

pub fn encode(serial: u32, m: &Out) -> Vec<u8> {
    let mut body = Enc::default();
    for v in &m.body {
        body.put(v);
    }
    let sig: String = m.body.iter().map(Value::signature).collect();
    let field = |code: u8, v: Value| Value::Struct(vec![Value::Byte(code), Value::v(v)]);
    let mut fields = vec![];
    if !m.path.is_empty() {
        fields.push(field(1, Value::Path(m.path.into())));
    }
    if !m.interface.is_empty() {
        fields.push(field(2, Value::s(m.interface)));
    }
    if !m.member.is_empty() {
        fields.push(field(3, Value::s(m.member)));
    }
    if !m.error.is_empty() {
        fields.push(field(4, Value::s(m.error)));
    }
    if let Some(r) = m.reply_to {
        fields.push(field(5, Value::U32(r)));
    }
    if !m.destination.is_empty() {
        fields.push(field(6, Value::s(m.destination)));
    }
    if !sig.is_empty() {
        fields.push(field(8, Value::Sig(sig)));
    }
    let mut h = Enc::default();
    h.buf.extend([b'l', m.kind, m.flags, 1]);
    h.buf.extend((body.buf.len() as u32).to_le_bytes());
    h.buf.extend(serial.to_le_bytes());
    h.put(&Value::Array("(yv)".into(), fields));
    h.pad(8);
    h.buf.extend(body.buf);
    h.buf
}

// ---- reading --------------------------------------------------------------------------------------------------

struct Dec<'a> {
    b: &'a [u8],
    pos: usize,
    le: bool,
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("D-Bus: {what}"))
}

/// Where the single complete type starting at `sig[i]` ends.
fn type_end(sig: &[u8], i: usize, depth: usize) -> io::Result<usize> {
    if depth > MAX_DEPTH {
        return Err(bad("signature nests too deep"));
    }
    match sig.get(i) {
        None => Err(bad("signature ends early")),
        Some(b'a') => type_end(sig, i + 1, depth + 1),
        Some(&open @ (b'(' | b'{')) => {
            let close = if open == b'(' { b')' } else { b'}' };
            // An empty struct takes no bytes: an array of them would never end.
            if sig.get(i + 1) == Some(&close) {
                return Err(bad("empty struct"));
            }
            let mut j = i + 1;
            while sig.get(j) != Some(&close) {
                j = type_end(sig, j, depth + 1)?;
            }
            Ok(j + 1)
        }
        Some(_) => Ok(i + 1),
    }
}

impl Dec<'_> {
    fn align(&mut self, a: usize) -> io::Result<()> {
        let p = self.pos.next_multiple_of(a);
        if p > self.b.len() {
            return Err(bad("message ends early"));
        }
        self.pos = p;
        Ok(())
    }
    fn take(&mut self, n: usize) -> io::Result<&[u8]> {
        let end = self.pos.checked_add(n).filter(|e| *e <= self.b.len()).ok_or_else(|| bad("message ends early"))?;
        let s = &self.b[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn fixed<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        self.align(N)?;
        let s = self.take(N)?;
        let mut a: [u8; N] = s.try_into().map_err(|_| bad("short"))?;
        if !self.le {
            a.reverse();
        }
        Ok(a)
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.fixed()?))
    }
    fn string(&mut self, len: usize) -> io::Result<String> {
        let s = self.take(len)?.to_vec();
        if self.take(1)? != [0] {
            return Err(bad("string without its end"));
        }
        String::from_utf8(s).map_err(|_| bad("string that is not UTF-8"))
    }

    /// One value of the type at `sig[i]`.
    fn value(&mut self, sig: &[u8], i: usize, depth: usize) -> io::Result<Value> {
        if depth > MAX_DEPTH {
            return Err(bad("value nests too deep"));
        }
        let t = *sig.get(i).ok_or_else(|| bad("signature ends early"))?;
        Ok(match t {
            b'y' => Value::Byte(self.take(1)?[0]),
            b'b' => Value::Bool(self.u32()? != 0),
            b'n' => Value::I16(i16::from_le_bytes(self.fixed()?)),
            b'q' => Value::U16(u16::from_le_bytes(self.fixed()?)),
            b'i' => Value::I32(i32::from_le_bytes(self.fixed()?)),
            b'u' | b'h' => Value::U32(self.u32()?),
            b'x' => Value::I64(i64::from_le_bytes(self.fixed()?)),
            b't' => Value::U64(u64::from_le_bytes(self.fixed()?)),
            b'd' => Value::F64(f64::from_le_bytes(self.fixed()?)),
            b's' | b'o' => {
                let n = self.u32()? as usize;
                let s = self.string(n)?;
                if t == b's' { Value::Str(s) } else { Value::Path(s) }
            }
            b'g' => {
                let n = self.take(1)?[0] as usize;
                Value::Sig(self.string(n)?)
            }
            b'v' => {
                let n = self.take(1)?[0] as usize;
                let s = self.string(n)?;
                let sb = s.as_bytes();
                if sb.is_empty() || type_end(sb, 0, 0)? != sb.len() {
                    return Err(bad("variant with more than one type"));
                }
                Value::v(self.value(sb, 0, depth + 1)?)
            }
            b'a' => {
                let n = self.u32()? as usize;
                if n > MAX_MESSAGE {
                    return Err(bad("array too long"));
                }
                let e = i + 1;
                let e_end = type_end(sig, e, depth)?;
                self.align(align_of(*sig.get(e).ok_or_else(|| bad("array without a type"))?))?;
                let end =
                    self.pos.checked_add(n).filter(|x| *x <= self.b.len()).ok_or_else(|| bad("array past the end"))?;
                // Bytes stay bytes: one Value per byte would multiply the memory by forty.
                if sig[e] == b'y' {
                    return Ok(Value::Bytes(self.take(n)?.to_vec()));
                }
                let mut items = vec![];
                while self.pos < end {
                    let at = self.pos;
                    items.push(self.value(sig, e, depth + 1)?);
                    if self.pos == at {
                        return Err(bad("array element of no size"));
                    }
                }
                if self.pos != end {
                    return Err(bad("array length does not match"));
                }
                Value::Array(String::from_utf8_lossy(&sig[e..e_end]).into_owned(), items)
            }
            b'(' | b'{' => {
                self.align(8)?;
                let close = if t == b'(' { b')' } else { b'}' };
                let mut j = i + 1;
                let mut f = vec![];
                while sig.get(j) != Some(&close) {
                    f.push(self.value(sig, j, depth + 1)?);
                    j = type_end(sig, j, depth + 1)?;
                }
                if t == b'{' {
                    let [k, v]: [Value; 2] = f.try_into().map_err(|_| bad("dictionary entry without two parts"))?;
                    Value::Entry(Box::new(k), Box::new(v))
                } else {
                    Value::Struct(f)
                }
            }
            _ => return Err(bad("unknown type")),
        })
    }

    fn values(&mut self, sig: &str) -> io::Result<Vec<Value>> {
        let s = sig.as_bytes();
        let mut i = 0;
        let mut out = vec![];
        while i < s.len() {
            out.push(self.value(s, i, 0)?);
            i = type_end(s, i, 0)?;
        }
        Ok(out)
    }
}

#[derive(Debug, Default, Clone)]
pub struct Msg {
    pub kind: u8,
    pub flags: u8,
    pub serial: u32,
    pub path: String,
    pub interface: String,
    pub member: String,
    pub error: String,
    pub reply_to: Option<u32>,
    pub sender: String,
    pub destination: String,
    pub signature: String,
    pub body: Vec<Value>,
}

impl Msg {
    pub fn wants_reply(&self) -> bool {
        self.kind == METHOD_CALL && self.flags & NO_REPLY_EXPECTED == 0
    }
    pub fn arg(&self, n: usize) -> Option<&Value> {
        self.body.get(n)
    }
}

/// The length of the message at the start of `b`, once its fixed part is there.
fn message_len(b: &[u8]) -> io::Result<Option<usize>> {
    if b.len() < 16 {
        return Ok(None);
    }
    let le = match b[0] {
        b'l' => true,
        b'B' => false,
        _ => return Err(bad("unknown byte order")),
    };
    let u = |o: usize| {
        let a: [u8; 4] = b[o..o + 4].try_into().unwrap_or_default();
        if le { u32::from_le_bytes(a) } else { u32::from_be_bytes(a) }
    };
    let total = (16 + u(12) as usize).next_multiple_of(8) + u(4) as usize;
    if total > PROTOCOL_MAX {
        return Err(bad("message longer than the protocol allows"));
    }
    Ok(Some(total))
}

pub fn decode(b: &[u8]) -> io::Result<Msg> {
    let le = b.first() == Some(&b'l');
    let mut d = Dec { b, pos: 0, le };
    let head = d.take(4)?.to_vec();
    let body_len = d.u32()? as usize;
    let serial = d.u32()?;
    let fields = d.value(b"a(yv)", 0, 0)?;
    d.align(8)?;
    let mut m = Msg { kind: head[1], flags: head[2], serial, ..Msg::default() };
    for f in fields.items() {
        let [code, v] = f.items() else { continue };
        let s = || v.as_str().unwrap_or("").to_string();
        match code {
            Value::Byte(1) => m.path = s(),
            Value::Byte(2) => m.interface = s(),
            Value::Byte(3) => m.member = s(),
            Value::Byte(4) => m.error = s(),
            Value::Byte(5) => m.reply_to = v.as_i64().map(|n| n as u32),
            Value::Byte(6) => m.destination = s(),
            Value::Byte(7) => m.sender = s(),
            Value::Byte(8) => m.signature = s(),
            _ => {}
        }
    }
    let start = d.pos;
    if start + body_len != b.len() {
        return Err(bad("body length does not match"));
    }
    m.body = d.values(&m.signature.clone())?;
    if d.pos != b.len() {
        return Err(bad("body longer than its signature"));
    }
    Ok(m)
}

// ---- the connection ---------------------------------------------------------------------------------------------

/// Where the session bus is: `DBUS_SESSION_BUS_ADDRESS`, else the usual socket in the runtime folder.
fn connect_address(addr: &str) -> io::Result<UnixStream> {
    let mut last = bad("no usable address");
    for one in addr.split(';') {
        let Some(rest) = one.strip_prefix("unix:") else { continue };
        let kv: Vec<(&str, &str)> = rest.split(',').filter_map(|p| p.split_once('=')).collect();
        let get = |k: &str| kv.iter().find(|(a, _)| *a == k).map(|(_, v)| unescape(v));
        let r = if let Some(p) = get("path") {
            UnixStream::connect(p)
        } else if let Some(name) = get("abstract") {
            use std::os::linux::net::SocketAddrExt;
            std::os::unix::net::SocketAddr::from_abstract_name(name.as_bytes())
                .and_then(|a| UnixStream::connect_addr(&a))
        } else {
            continue;
        };
        match r {
            Ok(s) => return Ok(s),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// D-Bus addresses escape bytes as %XX.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && let Some(n) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(n);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn session_address() -> Option<String> {
    if let Some(a) = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok().filter(|a| !a.is_empty()) {
        return Some(a);
    }
    let dir = std::env::var("XDG_RUNTIME_DIR").ok().filter(|d| !d.is_empty())?;
    let p = std::path::Path::new(&dir).join("bus");
    p.exists().then(|| format!("unix:path={}", p.display()))
}

fn my_uid() -> u32 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata("/proc/self").map_or(u32::MAX, |m| m.uid())
}

/// The sending half: shared by the threads that send.
pub struct Sender {
    stream: Mutex<UnixStream>,
    serial: AtomicU32,
}

impl Sender {
    /// Sends `m`; returns its serial.
    pub fn send(&self, m: &Out) -> io::Result<u32> {
        let serial = self.serial.fetch_add(1, Ordering::Relaxed);
        let bytes = encode(serial, m);
        let mut s = self.stream.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.write_all(&bytes)?;
        Ok(serial)
    }

    pub fn reply(&self, to: &Msg, body: Vec<Value>) -> io::Result<()> {
        if to.wants_reply() {
            self.send(&Out {
                kind: METHOD_RETURN,
                destination: &to.sender,
                reply_to: Some(to.serial),
                body,
                ..Out::default()
            })?;
        }
        Ok(())
    }

    pub fn error(&self, to: &Msg, name: &str, text: &str) -> io::Result<()> {
        if to.wants_reply() {
            let body = vec![Value::s(text)];
            self.send(&Out {
                kind: ERROR,
                destination: &to.sender,
                reply_to: Some(to.serial),
                error: name,
                body,
                ..Out::default()
            })?;
        }
        Ok(())
    }

    pub fn signal(&self, path: &str, interface: &str, member: &str, body: Vec<Value>) -> io::Result<()> {
        self.send(&Out { kind: SIGNAL, path, interface, member, body, ..Out::default() }).map(|_| ())
    }

    /// A call whose answer comes later through `Bus::next` (its serial is returned).
    pub fn call(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
    ) -> io::Result<u32> {
        self.send(&Out { kind: METHOD_CALL, destination, path, interface, member, body, ..Out::default() })
    }
}

pub struct Bus {
    pub tx: std::sync::Arc<Sender>,
    rx: UnixStream,
    buf: Vec<u8>,
    /// Messages read while waiting for a reply, given out by `next` first.
    queued: VecDeque<Msg>,
    /// Bytes still to drop of a message too long to read.
    skip: usize,
    /// This connection's unique name (":1.42").
    pub name: String,
}

const DBUS: &str = "org.freedesktop.DBus";
const DBUS_PATH: &str = "/org/freedesktop/DBus";

impl Bus {
    pub fn session() -> io::Result<Bus> {
        let addr = session_address().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no session bus"))?;
        Bus::connect(&addr)
    }

    pub fn connect(addr: &str) -> io::Result<Bus> {
        let mut s = connect_address(addr)?;
        s.set_read_timeout(Some(Duration::from_secs(10)))?;
        let hex: String = my_uid().to_string().bytes().map(|b| format!("{b:02x}")).collect();
        s.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
        // One line, read byte by byte so that nothing after it is taken.
        let mut line = vec![];
        let mut one = [0u8; 1];
        while !line.ends_with(b"\r\n") {
            if line.len() > 512 || s.read(&mut one)? == 0 {
                return Err(bad("the bus closed while authenticating"));
            }
            line.push(one[0]);
        }
        if !line.starts_with(b"OK ") {
            return Err(bad("the bus refused this user"));
        }
        s.write_all(b"BEGIN\r\n")?;
        let tx = std::sync::Arc::new(Sender { stream: Mutex::new(s.try_clone()?), serial: AtomicU32::new(1) });
        let mut bus = Bus { tx, rx: s, buf: vec![], queued: VecDeque::new(), skip: 0, name: String::new() };
        let r = bus.call_wait(DBUS, DBUS_PATH, DBUS, "Hello", vec![], Duration::from_secs(10))?;
        bus.name = r.arg(0).and_then(Value::as_str).unwrap_or("").to_string();
        Ok(bus)
    }

    /// The next message, or None when nothing came within `wait`.
    pub fn next(&mut self, wait: Duration) -> io::Result<Option<Msg>> {
        if let Some(m) = self.queued.pop_front() {
            return Ok(Some(m));
        }
        let until = Instant::now() + wait;
        loop {
            if self.skip > 0 {
                let k = self.skip.min(self.buf.len());
                self.buf.drain(..k);
                self.skip -= k;
            }
            if self.skip == 0
                && let Some(n) = message_len(&self.buf)?
            {
                if n > MAX_MESSAGE {
                    // Too long to be for this icon: dropped as it comes, never held whole.
                    self.skip = n;
                    continue;
                }
                if self.buf.len() >= n {
                    let m = decode(&self.buf[..n]);
                    self.buf.drain(..n);
                    match m {
                        Ok(m) => return Ok(Some(m)),
                        // A message that does not read is skipped; the next one starts right after it.
                        Err(e) => {
                            eprintln!("penjing-tray: skipped a message: {e}");
                            continue;
                        }
                    }
                }
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Ok(None);
            }
            self.rx.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
            let mut chunk = [0u8; 8192];
            match self.rx.read(&mut chunk) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the session bus closed")),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
                    ) => {}
                Err(e) => return Err(e),
            }
        }
    }

    /// Calls and waits for the answer; what else arrives meanwhile waits in the queue for `next`.
    pub fn call_wait(
        &mut self,
        dest: &str,
        path: &str,
        iface: &str,
        member: &str,
        body: Vec<Value>,
        wait: Duration,
    ) -> io::Result<Msg> {
        let serial = self.tx.call(dest, path, iface, member, body)?;
        let until = Instant::now() + wait;
        let mut kept = VecDeque::new();
        let r = loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break Err(io::Error::new(io::ErrorKind::TimedOut, format!("no answer to {member}")));
            }
            // Read from the socket only: queued messages are not the answer.
            let saved = std::mem::take(&mut self.queued);
            let m = self.next(left);
            self.queued = saved;
            match m? {
                Some(m) if m.reply_to == Some(serial) && m.kind == METHOD_RETURN => break Ok(m),
                Some(m) if m.reply_to == Some(serial) && m.kind == ERROR => {
                    let text = m.arg(0).and_then(Value::as_str).unwrap_or("").to_string();
                    break Err(io::Error::other(format!("{}: {text}", m.error)));
                }
                Some(m) => kept.push_back(m),
                None => {}
            }
        };
        self.queued.extend(kept);
        r
    }

    /// The bus daemon's own methods.
    pub fn daemon(&mut self, member: &str, body: Vec<Value>) -> io::Result<Msg> {
        self.call_wait(DBUS, DBUS_PATH, DBUS, member, body, Duration::from_secs(10))
    }

    pub fn has_owner(&mut self, name: &str) -> io::Result<bool> {
        Ok(self.daemon("NameHasOwner", vec![Value::s(name)])?.arg(0).and_then(Value::as_bool).unwrap_or(false))
    }

    /// Asks for a well-known name; true when this connection now owns it (never queued behind another owner).
    pub fn request_name(&mut self, name: &str) -> io::Result<bool> {
        const DO_NOT_QUEUE: u32 = 4;
        let r = self.daemon("RequestName", vec![Value::s(name), Value::U32(DO_NOT_QUEUE)])?;
        Ok(matches!(r.arg(0).and_then(Value::as_i64), Some(1 | 4)))
    }

    pub fn add_match(&mut self, rule: &str) -> io::Result<()> {
        self.daemon("AddMatch", vec![Value::s(rule)]).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_reads_back_as_written() {
        let layout = Value::Struct(vec![
            Value::I32(0),
            Value::dict(vec![("children-display", Value::s("submenu"))]),
            Value::Array(
                "v".into(),
                vec![Value::v(Value::Struct(vec![
                    Value::I32(1),
                    Value::dict(vec![("label", Value::s("Open"))]),
                    Value::Array("v".into(), vec![]),
                ]))],
            ),
        ]);
        let out = Out {
            kind: METHOD_RETURN,
            destination: ":1.7",
            reply_to: Some(3),
            body: vec![Value::U32(2), layout.clone()],
            ..Out::default()
        };
        let bytes = encode(9, &out);
        assert_eq!(message_len(&bytes).unwrap(), Some(bytes.len()));
        let m = decode(&bytes).unwrap();
        assert_eq!((m.kind, m.serial, m.reply_to, m.destination.as_str()), (METHOD_RETURN, 9, Some(3), ":1.7"));
        assert_eq!(m.signature, "u(ia{sv}av)");
        assert_eq!(m.body, vec![Value::U32(2), layout]);
        let child = &m.body[1].items()[2].items()[0];
        assert_eq!(child.items()[1].get("label").and_then(Value::as_str), Some("Open"));
    }

    /// A message with `sig` and a body of `body` bytes, as a peer could send it.
    fn raw(sig: &str, body: &[u8]) -> Vec<u8> {
        let mut m = encode(
            7,
            &Out {
                kind: SIGNAL,
                path: "/a",
                interface: "a.b",
                member: "C",
                body: vec![Value::Sig(sig.into())],
                ..Out::default()
            },
        );
        // Swap the body for the raw one and say its signature: the header's signature field is the last one.
        let body_at = m.len() - (sig.len() + 2);
        m.truncate(body_at);
        let at = m.windows(5).rposition(|w| w == [8, 1, b'g', 0, 1]).unwrap();
        m.truncate(at);
        let mut h = Enc { buf: m };
        h.put(&Value::Struct(vec![Value::Byte(8), Value::v(Value::Sig(sig.into()))]));
        let fields_len = (h.buf.len() - 16) as u32;
        h.buf[12..16].copy_from_slice(&fields_len.to_le_bytes());
        h.pad(8);
        h.buf[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
        h.buf.extend(body);
        h.buf
    }

    #[test]
    fn hostile_bodies_end_in_an_error_not_a_hang() {
        // An array of empty structs, directly and inside a variant: no element takes a byte.
        assert!(decode(&raw("a()", &[16, 0, 0, 0, 0, 0, 0, 0])).is_err());
        let mut v = vec![3, b'a', b'(', b')', 0, 16, 0, 0, 0];
        v.resize(24, 0);
        assert!(decode(&raw("v", &v)).is_err());
        // A good message reads with this test's own framing, so the cases above fail for their content.
        assert_eq!(decode(&raw("u", &[5, 0, 0, 0])).unwrap().body, vec![Value::U32(5)]);
        // A large byte array is read as bytes, not one value per byte.
        let mut big = (200_000u32).to_le_bytes().to_vec();
        big.resize(4 + 200_000, 9);
        assert!(matches!(&decode(&raw("ay", &big)).unwrap().body[0], Value::Bytes(b) if b.len() == 200_000));
    }

    #[test]
    fn the_bus_skips_bad_and_long_messages() {
        let (mut peer, mine) = UnixStream::pair().unwrap();
        let tx =
            std::sync::Arc::new(Sender { stream: Mutex::new(mine.try_clone().unwrap()), serial: AtomicU32::new(1) });
        let mut bus = Bus { tx, rx: mine, buf: vec![], queued: VecDeque::new(), skip: 0, name: String::new() };
        let bad = raw("a()", &[16, 0, 0, 0, 0, 0, 0, 0]);
        let mut long = (2_000_000u32).to_le_bytes().to_vec();
        long.resize(4 + 2_000_000, 1);
        let long = raw("ay", &long);
        let good = raw("u", &[5, 0, 0, 0]);
        std::thread::spawn(move || {
            for m in [bad, long, good] {
                peer.write_all(&m).unwrap();
            }
        });
        let m = bus.next(Duration::from_secs(5)).unwrap().expect("the good message");
        assert_eq!(m.body, vec![Value::U32(5)]);
    }

    #[test]
    fn bad_messages_are_refused() {
        let bytes = encode(
            1,
            &Out {
                kind: SIGNAL,
                path: "/a",
                interface: "a.b",
                member: "C",
                body: vec![Value::s("x")],
                ..Out::default()
            },
        );
        for cut in [20, bytes.len() - 1] {
            assert!(decode(&bytes[..cut]).is_err());
        }
        assert!(type_end(b"a(ii", 0, 0).is_err());
        assert_eq!(type_end(b"a{sv}i", 0, 0).unwrap(), 5);
        assert_eq!(unescape("/tmp/dbus%2dx"), "/tmp/dbus-x");
        let pix = encode(
            1,
            &Out { kind: METHOD_RETURN, reply_to: Some(1), body: vec![Value::Bytes(vec![1, 2, 3])], ..Out::default() },
        );
        assert_eq!(decode(&pix).unwrap().body, vec![Value::Bytes(vec![1, 2, 3])]);
    }
}
