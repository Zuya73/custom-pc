#[path = "../link.rs"]
mod link;
use serde_json::{json, Value};
use std::{
    io::{self, Read, Write},
    sync::atomic::Ordering::SeqCst,
};
fn main() -> io::Result<()> {
    if std::env::args().nth(1).as_deref()
        != Some("chrome-extension://jdllgpomlnhdcbkbmcfjkokmcnfkoekl/")
    {
        return Ok(());
    }
    let Some(link) = link::Link::open() else {
        return Ok(());
    };
    let cover = link::Cover::open();
    let d = link.data();
    if cover.is_some() {
        let hello = br#"{"coverSize":88}"#;
        let mut out = io::stdout().lock();
        out.write_all(&(hello.len() as u32).to_le_bytes())?;
        out.write_all(hello)?;
        out.flush()?;
    }
    d.cmd.store(0, SeqCst);
    std::thread::spawn(|| {
        let Some(link) = link::Link::open() else {
            return;
        };
        loop {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let c = link.data().cmd.load(SeqCst);
            if c == 0 {
                continue;
            }
            let Some((_, b)) = link.read() else { continue };

            // Only dequeue once a complete snapshot was available.
            if link
                .data()
                .cmd
                .compare_exchange(c, 0, SeqCst, SeqCst)
                .is_err()
            {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<Value>(&b) else {
                continue;
            };
            let fraction = (c >> 3) & 1023;
            let Some(key) = v["key"].as_str() else {
                continue;
            };
            let valid = if c & 7 == 6 {
                c == link::seek_command(key, fraction)
            } else {
                link::command_tag(key) == c & !7
            };
            if !valid {
                continue;
            }
            let Some(action) =
                ["prev", "play", "next", "like", "shuffle", "repeat", "seek"].get((c & 7) as usize)
            else {
                continue;
            };
            let m = json!({"action":action,"key":v["key"],"fraction":if c&7==6{Some(fraction)}else{None}}).to_string();
            let mut out = io::stdout().lock();
            if out
                .write_all(&(m.len() as u32).to_le_bytes())
                .and_then(|_| out.write_all(m.as_bytes()))
                .and_then(|_| out.flush())
                .is_err()
            {
                break;
            }
        }
    });
    let mut stdin = io::stdin().lock();
    let mut size = [0; 4];
    let mut cover_id = None;
    while stdin.read_exact(&mut size).is_ok() {
        let n = u32::from_le_bytes(size) as usize;
        if n > 65536 {
            break;
        }
        let mut bytes = vec![0; n];
        stdin.read_exact(&mut bytes)?;
        let Ok(mut state) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        if !state.is_object() {
            continue;
        }
        if let Some(raw) = state.as_object_mut().and_then(|o| o.remove("cover")) {
            cover_id = None;
            if let (Some(raw), Some(album)) = (raw.as_str(), cover.as_ref()) {
                let buf = album.data();
                if raw.len() == buf.bytes.len() && raw.bytes().all(|v| v.is_ascii_hexdigit()) {
                    let before = buf.seq.load(SeqCst) & !1;
                    buf.seq.store(before + 1, SeqCst);
                    for (dst, byte) in buf.bytes.iter().zip(raw.bytes()) {
                        dst.store(byte, SeqCst);
                    }
                    buf.len.store(raw.len() as u32, SeqCst);
                    let seq = before.wrapping_add(2);
                    buf.seq.store(seq, SeqCst);
                    cover_id = Some(seq);
                }
            }
        }
        if let Some(seq) = cover_id {
            state["cover_id"] = seq.into();
        }
        let Ok(mut bytes) = serde_json::to_vec(&state) else {
            continue;
        };
        if bytes.len() > 4096 {
            state["art"] = "".into();
            let Ok(smaller) = serde_json::to_vec(&state) else {
                continue;
            };
            bytes = smaller;
        }
        if bytes.len() > 4096 {
            continue;
        }
        let n = bytes.len();
        let s = d.seq.load(SeqCst) & !1;
        d.seq.store(s + 1, SeqCst);
        for (dst, b) in d.bytes.iter().zip(bytes) {
            dst.store(b, SeqCst);
        }
        d.len.store(n as u32, SeqCst);
        d.seq.store(s.wrapping_add(2), SeqCst);
    }
    Ok(())
}
