//! Synchronous WinHTTP transport used by the application's weather worker.
use std::{ffi::c_void, ptr::null, time::Instant};
use windows_sys::{core::w, Win32::Networking::WinHttp::*};

pub(super) fn get(city: &super::CityRequest<'_>) -> Result<String, Failure> {
    let slug = city.slug();
    let path = if slug.is_empty() {
        "/pogoda/ru".to_owned()
    } else {
        format!("/pogoda/ru/{slug}")
    };
    retry(
        || download(&path),
        || std::thread::sleep(std::time::Duration::from_secs(2)),
    )
    .map_err(|e| {
        if !slug.is_empty() && e == Failure::Http(404) {
            Failure::City
        } else {
            e
        }
    })
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    Network(u32),
    Http(u32),
    Format,
    City,
}
impl Failure {
    fn last() -> Self {
        Self::Network(unsafe { windows_sys::Win32::Foundation::GetLastError() })
    }
    pub fn transient(self) -> bool {
        matches!(
            self,
            Self::Network(
                ERROR_WINHTTP_NAME_NOT_RESOLVED
                    | ERROR_WINHTTP_TIMEOUT
                    | ERROR_WINHTTP_CANNOT_CONNECT
                    | ERROR_WINHTTP_CONNECTION_ERROR
                    | ERROR_WINHTTP_RESEND_REQUEST
            )
        )
    }
    pub fn label(self) -> String {
        match self {
            Self::Network(ERROR_WINHTTP_NAME_NOT_RESOLVED) => {
                "Не удалось найти yandex.ru (DNS)".into()
            }
            Self::Network(ERROR_WINHTTP_TIMEOUT) => "Истекло время ожидания Яндекса".into(),
            Self::Network(code) => format!("Ошибка сети · {code}"),
            Self::Http(code) => format!("Яндекс · HTTP {code}"),
            Self::City => "Город не найден · укажите ссылку на Яндекс Погоду".into(),
            Self::Format => "Неполный ответ Яндекса".into(),
        }
    }
}
fn retry<T>(
    mut fetch: impl FnMut() -> Result<T, Failure>,
    pause: impl FnOnce(),
) -> Result<T, Failure> {
    match fetch() {
        Err(e) if e.transient() => {
            pause();
            fetch()
        }
        other => other,
    }
}

struct Request(*mut c_void);
impl Request {
    fn new(h: *mut c_void) -> Result<Self, Failure> {
        if h.is_null() {
            Err(Failure::last())
        } else {
            Ok(Self(h))
        }
    }
}
impl Drop for Request {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn download(path: &str) -> Result<String, Failure> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let started = Instant::now();
    // Synchronous WinHTTP runs only on the weather worker. Handles are closed in reverse order.
    unsafe {
        let session = Request::new(WinHttpOpen(
            w!("NeonTokyo/1.0"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 4500, 5000, 5000, 8500) == 0 {
            return Err(Failure::last());
        }
        let host = Request::new(WinHttpConnect(session.0, w!("yandex.ru"), 443, 0))?;
        let req = Request::new(WinHttpOpenRequest(
            host.0,
            w!("GET"),
            path.as_ptr(),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        if WinHttpSendRequest(
            req.0,
            w!("Accept-Language: ru-RU,ru\r\n"),
            u32::MAX,
            null(),
            0,
            0,
            0,
        ) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return Err(Failure::last());
        }
        let mut status = 0u32;
        if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(Failure::last());
        }
        if status != 200 {
            return Err(Failure::Http(status));
        }
        let mut buf = [0u8; 16384];
        let mut bytes = Vec::new();
        while bytes.len() < 6 * 1024 * 1024 {
            if started.elapsed().as_secs() >= 20 {
                return Err(Failure::Network(ERROR_WINHTTP_TIMEOUT));
            }
            let mut count = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut count) == 0 {
                return Err(Failure::last());
            }
            if count == 0 {
                return String::from_utf8(bytes).map_err(|_| Failure::Format);
            }
            bytes.extend_from_slice(&buf[..count as usize]);
        }
        Err(Failure::Format)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retries_only_temporary_network_errors_once() {
        let dns = Failure::Network(ERROR_WINHTTP_NAME_NOT_RESOLVED);
        let mut attempts = 0;
        let mut pauses = 0;
        assert_eq!(
            retry(
                || {
                    attempts += 1;
                    if attempts == 1 {
                        Err(dns)
                    } else {
                        Ok(42)
                    }
                },
                || pauses += 1
            ),
            Ok(42)
        );
        assert_eq!((attempts, pauses), (2, 1));
        attempts = 0;
        assert_eq!(
            retry::<()>(
                || {
                    attempts += 1;
                    Err(dns)
                },
                || pauses += 1
            ),
            Err(dns)
        );
        assert_eq!((attempts, pauses), (2, 2));
        for err in [
            Failure::Http(429),
            Failure::Http(403),
            Failure::Format,
            Failure::Network(ERROR_WINHTTP_SECURE_FAILURE),
        ] {
            assert_eq!(
                retry::<()>(|| Err(err), || panic!("unexpected retry")),
                Err(err)
            );
        }
    }
}
