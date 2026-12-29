// Chrome signs "Continue where you left off", and the signature is different
// on every PC but the same for every profile on one. So Chrome itself makes
// it: a hidden Chrome on an empty throwaway folder turns the setting on in its
// own settings page, and the signature it saves is kept for next time.
use crate::jsn::{self, Obj};
use crate::util::*;
use serde_json::{json, Value};
use std::ffi::c_void;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Registry::*;

// This PC's signature, or None when Chrome could not be asked. Takes a few
// seconds the first time and after a Chrome update.
pub fn get(cache: &Path, exe: &str) -> Option<String> {
    if !Path::new(exe).is_file() {
        return None;
    }
    let made_for = made_for(exe);
    let kept = jsn::read(cache).unwrap_or_default();
    if let Some(known) = jsn::text_at(&kept, "signature").filter(|s| !s.is_empty()) {
        if jsn::str_or(&kept, "madeFor", "") == made_for {
            return Some(known);
        }
    }
    let made = ask_chrome(exe).filter(|s| !s.is_empty())?;
    let mut keep = Obj::new();
    keep.insert("madeFor".into(), json!(made_for));
    keep.insert("signature".into(), json!(made));
    let _ = cache.parent().map(fs::create_dir_all);
    let _ = jsn::write(cache, &keep);
    Some(made)
}

// The PC and Chrome version a kept signature belongs to.
fn made_for(exe: &str) -> String {
    let mut id = [0u16; 128];
    let mut size = size_of_val(&id) as u32;
    let _ = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Cryptography"),
            w!("MachineGuid"),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(id.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let end = id.iter().position(|c| *c == 0).unwrap_or(0);
    let machine = std::env::var("COMPUTERNAME").unwrap_or_default();
    format!("{machine}|{}|{}", String::from_utf16_lossy(&id[..end]), version_of(exe).unwrap_or_default())
}

fn version_of(exe: &str) -> Option<String> {
    let name = HSTRING::from(exe);
    unsafe {
        let size = GetFileVersionInfoSizeW(&name, None);
        let mut data = vec![0u64; size as usize / 8 + 1];
        GetFileVersionInfoW(&name, None, size, data.as_mut_ptr().cast()).ok()?;
        let (mut found, mut length): (*mut c_void, u32) = (std::ptr::null_mut(), 0);
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut found, &mut length).as_bool() || found.is_null() {
            return None;
        }
        // SAFETY: "\" always answers with this structure, inside data.
        let info = &*(found as *const VS_FIXEDFILEINFO);
        let (ms, ls) = (info.dwFileVersionMS, info.dwFileVersionLS);
        Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xFFFF, ls >> 16, ls & 0xFFFF))
    }
}

fn ask_chrome(exe: &str) -> Option<String> {
    let root = std::env::temp_dir().join(format!("cps-signature-{}", unique()));
    fs::create_dir_all(&root).ok()?;
    let arguments = format!(
        "--headless=new --remote-debugging-port=0 --user-data-dir=\"{}\" --profile-directory=Default --no-first-run \
         --no-default-browser-check about:blank",
        root.display()
    );
    let made = Command::new(exe).raw_arg(arguments).spawn().ok().and_then(|mut chrome| {
        let made = turn_on(&mut chrome, &root);
        if !matches!(chrome.try_wait(), Ok(Some(_))) {
            let _ = chrome.kill();
            let _ = chrome.wait();
        }
        made
    });
    // Chrome's helpers let go of the folder a moment later.
    for _ in 0..20 {
        if fs::remove_dir_all(&root).is_ok() || !root.exists() {
            break;
        }
        sleep(Duration::from_millis(150));
    }
    made
}

fn turn_on(chrome: &mut Child, root: &Path) -> Option<String> {
    let deadline = Instant::now() + Duration::from_secs(20);
    // Chrome writes the port it chose, then its own address.
    let (port, browser) = loop {
        let door = fs::read_to_string(root.join("DevToolsActivePort")).unwrap_or_default();
        if let Some((port, address)) = door.split_once('\n').filter(|(_, a)| !a.trim().is_empty()) {
            break (port.trim().to_string(), address.trim().to_string());
        }
        if Instant::now() > deadline || matches!(chrome.try_wait(), Ok(Some(_))) {
            return None;
        }
        sleep(Duration::from_millis(100));
    };
    let host = format!("127.0.0.1:{port}");
    let page = new_page(&host)?;

    // The page needs a moment before it can change settings.
    let ask = json!({
        "expression": "window.chrome && chrome.settingsPrivate ? \
            chrome.settingsPrivate.setPref('session.restore_on_startup', 1) : false",
        "awaitPromise": true, "returnByValue": true,
    });
    let yes = |answer: Value| answer.pointer("/result/result/value") == Some(&Value::Bool(true));
    while !send(&host, &page, "Runtime.evaluate", &ask).is_some_and(yes) {
        if Instant::now() > deadline {
            return None;
        }
        sleep(Duration::from_millis(150));
    }
    // Chrome saves its settings on the way out.
    send(&host, &browser, "Browser.close", &json!({}));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !matches!(chrome.try_wait(), Ok(Some(_))) {
        if Instant::now() > deadline {
            return None;
        }
        sleep(Duration::from_millis(100));
    }
    let folder = root.join("Default");
    if !crate::data::has_restore_session(&folder) {
        return None;
    }
    let saved = jsn::read(&folder.join("Secure Preferences")).ok()?;
    jsn::text_at(jsn::at(&saved, &["protection", "macs", "session"])?, "restore_on_startup")
}

fn connect(host: &str) -> Option<TcpStream> {
    let stream = TcpStream::connect(host).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(8))).ok()?;
    stream.set_write_timeout(Some(Duration::from_secs(8))).ok()?;
    Some(stream)
}

// Everything up to the empty line that ends an answer's headers.
fn headers(stream: &mut TcpStream) -> Option<String> {
    let mut read = Vec::new();
    let mut one = [0u8];
    while !read.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut one).ok()?;
        read.push(one[0]);
        if read.len() > 65536 {
            return None;
        }
    }
    String::from_utf8(read).ok()
}

// Opens Chrome's startup settings and returns that page's own address.
fn new_page(host: &str) -> Option<String> {
    let mut stream = connect(host)?;
    let ask = format!("PUT /json/new?chrome://settings/onStartup HTTP/1.1\r\nHost: {host}\r\nContent-Length: 0\r\n\r\n");
    stream.write_all(ask.as_bytes()).ok()?;
    let head = headers(&mut stream)?.to_lowercase();
    let length = head.lines().find_map(|l| l.strip_prefix("content-length:"))?.trim().parse::<usize>().ok()?;
    let mut body = vec![0u8; length.min(1 << 20)];
    stream.read_exact(&mut body).ok()?;
    let page = jsn::text_at(&jsn::parse(&body).ok()?, "webSocketDebuggerUrl")?;
    Some(format!("/{}", page.strip_prefix("ws://")?.split_once('/')?.1))
}

// One command to Chrome over a WebSocket, and its answer.
fn send(host: &str, path: &str, method: &str, params: &Value) -> Option<Value> {
    let mut stream = connect(host)?;
    let hello = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: Q2hyb21lIFByb2ZpbGUgUw==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(hello.as_bytes()).ok()?;
    if !headers(&mut stream)?.starts_with("HTTP/1.1 101") {
        return None;
    }
    // One whole text frame. A mask is required; one of zeros changes nothing.
    let message = json!({"id": 1, "method": method, "params": params}).to_string();
    let mut frame = vec![0x81, 0x80 | 126];
    frame.extend((message.len() as u16).to_be_bytes());
    frame.extend([0; 4]);
    frame.extend(message.as_bytes());
    stream.write_all(&frame).ok()?;

    let mut answer = Vec::new();
    loop {
        let mut head = [0u8; 2];
        stream.read_exact(&mut head).ok()?;
        let length = match head[1] & 0x7F {
            126 => {
                let mut size = [0u8; 2];
                stream.read_exact(&mut size).ok()?;
                u16::from_be_bytes(size) as u64
            }
            127 => {
                let mut size = [0u8; 8];
                stream.read_exact(&mut size).ok()?;
                u64::from_be_bytes(size)
            }
            short => short as u64,
        };
        let mut part = vec![0u8; usize::try_from(length).ok().filter(|l| *l < 1 << 24)?];
        stream.read_exact(&mut part).ok()?;
        match head[0] & 0x0F {
            0 | 1 => answer.extend(part),
            8 => return None,
            _ => continue, // a ping
        }
        if head[0] & 0x80 != 0 {
            return serde_json::from_slice(&answer).ok();
        }
    }
}
