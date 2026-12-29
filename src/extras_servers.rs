//! Public game status only. An explicit row click sends one A2S_INFO datagram
//! to one configured endpoint. No discovery, challenge retries or account data.
use super::*;
use std::net::{IpAddr, SocketAddr, ToSocketAddrs, UdpSocket};

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, c, _] = v.octets();
            !(v.is_private()
                || v.is_loopback()
                || v.is_link_local()
                || v.is_documentation()
                || a == 0
                || a >= 224
                || a == 100 && (64..128).contains(&b)
                || a == 198 && (18..=19).contains(&b)
                || a == 192 && b == 0 && c == 0)
        }
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..0x4000).contains(&a)
                && !(a == 0x2001 && (b == 0x0db8 || b < 0x200))
                && a != 0x2002
        }
    }
}
pub(crate) fn valid_server(addr: &str) -> bool {
    if let Ok(endpoint) = addr.parse::<SocketAddr>() {
        return endpoint.port() > 0 && public(endpoint.ip());
    }
    let Some((host, port)) = addr.rsplit_once(':') else {
        return false;
    };
    host.len() <= 253
        && host.contains('.')
        && host.bytes().any(|b| b.is_ascii_alphabetic())
        && host.split('.').all(|part| {
            !part.is_empty()
                && part.len() <= 63
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|v| v > 0)
}
fn parse(bytes: &[u8]) -> Option<String> {
    let packet = bytes.strip_prefix(&[255; 4])?;
    if packet.first() == Some(&0x41) && packet.len() == 5 {
        return Some("Нужен challenge".into());
    }
    let mut fields = packet.strip_prefix(&[0x49])?.get(1..)?;
    let mut map = String::new();
    for n in 0..4 {
        let end = fields.iter().position(|v| *v == 0)?;
        if end > 512 {
            return None;
        }
        if n == 1 {
            map = String::from_utf8_lossy(&fields[..end])
                .chars()
                .filter(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | ' '))
                .take(32)
                .collect();
        }
        fields = &fields[end + 1..]
    }
    let [_, _, players, max, _, _, _, _, _, ..] = *fields else {
        return None;
    };
    if max == 0 || players > max || !fields[9..].contains(&0) {
        return None;
    }
    let suffix = if map.is_empty() {
        String::new()
    } else {
        format!("  ·  {map}")
    };
    Some(format!("{players}/{max}{suffix}"))
}
fn query(addr: &str) -> Result<String, &'static str> {
    if !valid_server(addr) {
        return Err("Проверьте адрес");
    }
    let endpoint = addr
        .to_socket_addrs()
        .ok()
        .and_then(|mut ips| ips.find(|a| public(a.ip())))
        .ok_or("Нет публичного адреса")?;
    let socket = UdpSocket::bind(if endpoint.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    })
    .map_err(|_| "UDP недоступен")?;
    let timeout = Some(Duration::from_secs(2));
    socket
        .set_read_timeout(timeout)
        .map_err(|_| "UDP недоступен")?;
    socket
        .set_write_timeout(timeout)
        .map_err(|_| "UDP недоступен")?;
    socket.connect(endpoint).map_err(|_| "Ошибка адреса")?;
    socket
        .send(b"\xff\xff\xff\xffTSource Engine Query\0")
        .map_err(|_| "Ошибка запроса")?;
    let mut buf = [0; 4096];
    let n = socket.recv(&mut buf).map_err(|_| "Нет ответа")?;
    parse(&buf[..n]).ok_or("Неизвестный ответ")
}
#[derive(Default)]
pub(super) struct Server {
    pub(super) addr: String,
    pub(super) text: String,
    pending: Option<Receiver<String>>,
    last: Option<Instant>,
}
impl Server {
    pub(super) fn poll(&mut self, addr: &str) -> bool {
        if self.addr != addr {
            *self = Self {
                addr: addr.into(),
                ..Default::default()
            };
            return true;
        }
        if let Some(rx) = &self.pending {
            self.text = match rx.try_recv() {
                Ok(msg) => msg,
                Err(mpsc::TryRecvError::Disconnected) => "Запрос прерван".into(),
                _ => return false,
            };
            self.pending = None;
            return true;
        }
        false
    }
    pub(super) fn request(&mut self) {
        if self.pending.is_some()
            || self
                .last
                .is_some_and(|t| t.elapsed() < Duration::from_secs(5))
            || !valid_server(&self.addr)
        {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let addr = self.addr.clone();
        self.pending = Some(rx);
        self.last = Some(Instant::now());
        self.text = "Запрос…".into();
        std::thread::spawn(move || {
            let stamp = crate::draw::local().format("%H:%M").to_string();
            let result = query(&addr).unwrap_or_else(String::from);
            let _ = tx.send(format!("{stamp}  {result}"));
        });
    }
}
pub(super) fn draw(b: &mut Pixmap, fonts: &Fonts, servers: &[Server; 2]) {
    let s = b.width() as f32 / 412.;
    let label = |b: &mut Pixmap, txt: &str, x: f32, y: f32, size: f32, c| {
        text(b, &fonts.semibold, txt, (x * s, y * s), size * s, 0., c)
    };
    for (j, v) in servers.iter().enumerate() {
        let y = 71. + 44. * j as f32;
        label(b, ["Squad", "PZ"][j], 61., y + 4., 16., [ICE, PINK][j]);
        let addr = if v.addr.is_empty() {
            "Настройте адрес в Центре"
        } else {
            &v.addr
        };
        label(b, &shorten(fonts, addr, s, 275.), 244., y - 6., 14., PALE);
        let desc = if !v.text.is_empty() {
            &v.text
        } else if valid_server(addr) {
            "Проверить  ›"
        } else {
            "host:query_port"
        };
        label(
            b,
            &shorten(fonts, desc, s, 280.),
            244.,
            y + 12.,
            13.,
            if j == 0 { LILAC } else { WHITE },
        )
    }
}
#[test]
fn explicit_public_address_only() {
    for s in [
        "",
        "localhost",
        "name",
        "a.b",
        "a.b:0",
        "a.b:65536",
        "https://example.com:12",
        "a.b:1234/path",
        "127.0.0.1:1234",
        "192.168.10.2:10",
        "[::1]:3",
        "255.255.255.255:88",
        "a.b:23-45",
    ] {
        assert!(!valid_server(s), "{s}")
    }
    assert!(valid_server("squad.example.org:27015"));
}
#[test]
fn a2s_fixture_only() {
    let packet = b"\xff\xff\xff\xffI\x11Test\0Map_1\0Game\0Squad\0\x01\x02\x21\x64\0dw\0\x01v1\0";
    assert_eq!(parse(packet).as_deref(), Some("33/100  ·  Map_1"));
    for end in 0..packet.len() {
        assert_eq!(parse(&packet[..end]), None);
    }
    assert_eq!(
        parse(b"\xff\xff\xff\xffAabcd").as_deref(),
        Some("Нужен challenge")
    );
    let mut server = Server::default();
    let (tx, rx) = mpsc::channel();
    server.pending = Some(rx);
    tx.send("старый ответ".into()).unwrap();
    assert!(server.poll("new.example.org:12"));
    assert!(server.text.is_empty());
}
