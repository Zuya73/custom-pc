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
    let d = link.data();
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
    while stdin.read_exact(&mut size).is_ok() {
        let n = u32::from_le_bytes(size) as usize;
        if n > 4096 {
            break;
        }
        let mut bytes = vec![0; n];
        stdin.read_exact(&mut bytes)?;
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
