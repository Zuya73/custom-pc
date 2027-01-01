//! Synchronous WinHTTP transport used by the application's weather worker.
use std::{
    ffi::c_void,
    ptr::null,
    time::{Duration, SystemTime},
};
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
                    | ERROR_WINHTTP_AUTODETECTION_FAILED
                    | ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR
                    | ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT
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
const MAX_BODY: usize = 6 * 1024 * 1024;
fn read_body(
    length: Option<u64>,
    mut read: impl FnMut(&mut [u8]) -> Result<usize, Failure>,
    expired: impl Fn() -> bool,
) -> Result<String, Failure> {
    if length.is_some_and(|len| len > MAX_BODY as u64) {
        return Err(Failure::Format);
    }
    let mut buf = [0u8; 16384];
    let mut bytes = Vec::new();
    loop {
        if expired() {
            return Err(Failure::Network(ERROR_WINHTTP_TIMEOUT));
        }
        let count = read(&mut buf)?;
        if count == 0 {
            // The final blocking read can itself span sleep/resume.
            if expired() {
                return Err(Failure::Network(ERROR_WINHTTP_TIMEOUT));
            }
            if length.is_some_and(|len| bytes.len() as u64 != len) {
                return Err(Failure::Network(ERROR_WINHTTP_CONNECTION_ERROR));
            }
            return String::from_utf8(bytes).map_err(|_| Failure::Format);
        }
        if count > buf.len() || bytes.len() + count > MAX_BODY {
            return Err(Failure::Format);
        }
        bytes.extend_from_slice(&buf[..count]);
    }
}
fn download(path: &str) -> Result<String, Failure> {
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let started = SystemTime::now();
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
            WINHTTP_FLAG_SECURE | WINHTTP_FLAG_REFRESH,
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
        let mut size = 0u32;
        let length = if WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut size as *mut u32).cast(),
            &mut 4,
            std::ptr::null_mut(),
        ) != 0
        {
            Some(u64::from(size))
        } else {
            match Failure::last() {
                Failure::Network(ERROR_WINHTTP_HEADER_NOT_FOUND) => None,
                err => return Err(err),
            }
        };
        read_body(
            length,
            |buf| {
                let mut count = 0;
                if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut count)
                    == 0
                {
                    return Err(Failure::last());
                }
                Ok(count as usize)
            },
            || !started.elapsed().is_ok_and(|d| d < Duration::from_secs(20)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_or_suspended_transfer_is_retryable_even_at_eof() {
        use std::{cell::Cell, io::Read};
        for length in [None, Some(4), Some(5)] {
            let mut body = &b"test"[..];
            let result = read_body(length, |buf| Ok(body.read(buf).unwrap()), || false);
            if length == Some(5) {
                assert!(result.unwrap_err().transient());
            } else {
                assert_eq!(result.unwrap(), "test");
            }
        }
        let resumed = Cell::new(false);
        let result = read_body(
            None,
            |_| {
                resumed.set(true);
                Ok(0)
            },
            || resumed.get(),
        );
        assert_eq!(result, Err(Failure::Network(ERROR_WINHTTP_TIMEOUT)));
    }
    #[test]
    fn response_size_limit_is_inclusive_even_without_content_length() {
        for extra in [0, 1] {
            let mut remaining = MAX_BODY + extra;
            let result = read_body(
                None,
                |buf| {
                    let count = remaining.min(buf.len());
                    remaining -= count;
                    Ok(count)
                },
                || false,
            );
            assert_eq!(
                result.map(|s| s.len()),
                if extra == 0 {
                    Ok(MAX_BODY)
                } else {
                    Err(Failure::Format)
                }
            );
        }
        assert_eq!(
            read_body(Some(u64::MAX), |_| panic!("unexpected read"), || false),
            Err(Failure::Format)
        );
    }
    #[test]
    fn network_change_retries_proxy_discovery_but_not_invalid_scripts() {
        for code in [
            ERROR_WINHTTP_AUTODETECTION_FAILED,
            ERROR_WINHTTP_AUTO_PROXY_SERVICE_ERROR,
            ERROR_WINHTTP_UNABLE_TO_DOWNLOAD_SCRIPT,
        ] {
            assert!(Failure::Network(code).transient());
        }
        assert!(!Failure::Network(ERROR_WINHTTP_BAD_AUTO_PROXY_SCRIPT).transient());
    }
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
