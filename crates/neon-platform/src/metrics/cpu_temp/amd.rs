//! Optional read-only sampling via the user's installed Ryzen Master SDK.
use std::{
    fs::{self, File},
    io::{self, Read},
    mem::{size_of, zeroed},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
        process::CommandExt,
    },
    path::{Path, PathBuf, Prefix},
    process::{Child, Command, Stdio},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows::{core::PWSTR, Win32::System::Com::CoTaskMemFree};
use windows_sys::Win32::{
    Foundation::{ERROR_BROKEN_PIPE, HANDLE, WAIT_FAILED},
    Security::{
        Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE},
        WinTrust::*,
    },
    Storage::FileSystem::{FILE_ATTRIBUTE_REPARSE_POINT, FILE_SHARE_READ},
    System::{
        Pipes::PeekNamedPipe,
        Threading::{WaitForSingleObject, CREATE_NO_WINDOW},
    },
    UI::Shell::{FOLDERID_ProgramFilesX64, SHGetKnownFolderPath},
};

const CLI: &str = r"AMD\RyzenMasterSDK\AMDRyzenMasterCLI\bin-prebuilt\AMDRyzenMasterCLI.exe";
const MAX_OUTPUT: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(8);

fn tool() -> Option<PathBuf> {
    // Resolve the machine's actual Program Files, never PATH or environment overrides.
    let mut raw = null_mut();
    let mut path = unsafe {
        if SHGetKnownFolderPath(&FOLDERID_ProgramFilesX64, 0, null_mut(), &mut raw) < 0 {
            return None;
        }
        let value = PWSTR(raw).to_string();
        CoTaskMemFree(Some(raw.cast()));
        PathBuf::from(value.ok()?)
    };
    if !path.is_absolute()
        || !matches!(path.components().next()?, std::path::Component::Prefix(p) if matches!(p.kind(), Prefix::Disk(_)))
    {
        return None;
    }
    for component in Path::new(CLI) {
        path.push(component);
        if fs::symlink_metadata(&path).ok()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return None;
        }
    }
    Some(path)
}

// Inspect the leaf signer of the verified executable, not its timestamp authority.
unsafe fn amd_signer(state: HANDLE) -> bool {
    let provider = WTHelperProvDataFromStateData(state);
    if provider.is_null() {
        return false;
    }
    let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    if signer.is_null() {
        return false;
    }
    let cert = WTHelperGetProvCertFromChain(signer, 0);
    if cert.is_null() || (*cert).pCert.is_null() {
        return false;
    }
    let mut name = [0u16; 128];
    let len = CertGetNameStringW(
        (*cert).pCert,
        CERT_NAME_SIMPLE_DISPLAY_TYPE,
        0,
        null(),
        name.as_mut_ptr(),
        name.len() as u32,
    ) as usize;
    if !(2..name.len()).contains(&len) {
        return false;
    }
    matches!(
        String::from_utf16_lossy(&name[..len - 1]).as_str(),
        "Advanced Micro Devices" | "Advanced Micro Devices, Inc."
    )
}

fn trusted(path: &Path) -> Option<File> {
    // Keep the file protected against replacement through CreateProcess. Use the
    // local Windows trust cache only, without pinning a specific SDK version.
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)
        .ok()?;
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        let mut info = WINTRUST_FILE_INFO {
            cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
            pcwszFilePath: wide.as_ptr(),
            hFile: file.as_raw_handle(),
            pgKnownSubject: null_mut(),
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of::<WINTRUST_DATA>() as u32,
            dwUIChoice: WTD_UI_NONE,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..zeroed()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let valid = WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast()) == 0
            && !data.hWVTStateData.is_null()
            && amd_signer(data.hWVTStateData);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(null_mut(), &mut action, (&raw mut data).cast());
        valid.then_some(file)
    }
}

fn parse(text: &str) -> Option<i32> {
    // The PM table includes thermal limits and other temperatures as well.
    let reading = text.lines().find_map(|line| {
        let field = line.trim_start().strip_prefix("GetCurrentTemperature")?;
        field.starts_with([' ', '\t', '.', ':']).then_some(field)
    })?;
    let mut parts = reading
        .trim_start_matches([' ', '\t', '.', ':'])
        .split_whitespace();
    let value = parts.next()?.replace(',', ".").parse::<f32>().ok()?;
    (parts.next()?.eq_ignore_ascii_case("Celsius")
        && parts.next().is_none()
        && (1.0..=130.0).contains(&value))
    .then(|| value.round() as i32)
}

fn collect(child: &mut Child) -> Option<i32> {
    let deadline = Instant::now() + TIMEOUT;
    let mut output = Vec::new();
    while Instant::now() < deadline {
        let status = child.try_wait().ok()?;
        let pipe = child.stdout.as_mut()?;
        let mut available = 0;
        // Drain only bytes available now. A hung child or inherited write handle
        // must never leave a reader thread blocked on EOF.
        if unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut available,
                null_mut(),
            )
        } == 0
            && io::Error::last_os_error().raw_os_error() != Some(ERROR_BROKEN_PIPE as i32)
        {
            return None;
        }
        if available > 0 {
            let offset = output.len();
            let end = offset.checked_add(available as usize)?;
            if end > MAX_OUTPUT {
                return None;
            }
            output.resize(end, 0);
            pipe.read_exact(&mut output[offset..]).ok()?;
        } else if let Some(exit) = status {
            return if exit.success() {
                parse(&String::from_utf8_lossy(&output))
            } else {
                None
            };
        } else if unsafe { WaitForSingleObject(child.as_raw_handle(), 40) } == WAIT_FAILED {
            return None;
        }
    }
    None
}

pub(super) fn read() -> super::Probe {
    use super::Probe;
    let Some(path) = tool() else {
        return Probe::Unavailable;
    };
    let Some(_verified) = trusted(&path) else {
        return Probe::Unavailable;
    };
    query(&path).map_or(Probe::Missed, Probe::Reading)
}

fn query(path: &Path) -> Option<i32> {
    let mut child = Command::new(path)
        .current_dir(path.parent()?)
        .args(["-a", "GetPMTableData"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let value = collect(&mut child);
    if value.is_none() {
        let _ = child.kill();
    }
    let _ = child.wait();
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_live_cpu_field_is_used() {
        let limits = "GetPMTableData ... cHTC Current Limit: 89.0 celsius";
        assert_eq!(parse(limits), None);
        assert_eq!(
            parse(&format!(
                "{limits}\r\nGetCurrentTemperature .... 52.34 Celsius\r\n"
            )),
            Some(52)
        );
        assert_eq!(parse("  GetCurrentTemperature: 52,72 celsius"), Some(53));
    }

    #[test]
    fn rejects_errors_bad_units_and_invalid_samples() {
        for bad in [
            "Deprecated API",
            "255 Celsius",
            "0 Celsius",
            "NaN Celsius",
            "-5 Celsius",
            "55 Fahrenheit",
            "45 Celsius invalid",
            "inf Celsius",
        ] {
            assert_eq!(parse(&format!("GetCurrentTemperature .... {bad}")), None);
        }
        assert_eq!(parse("GetCurrentTemperatureLimit ... 89 Celsius"), None);
    }
}
