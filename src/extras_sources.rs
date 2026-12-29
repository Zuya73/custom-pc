//! Optional local data. Run only on a worker and only for visible cards.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};
use windows_sys::{
    core::w,
    Win32::{
        Foundation::CloseHandle,
        System::{Registry::*, Threading::*},
        UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO},
    },
};

pub(super) fn bin() -> Option<(u64, u64)> {
    let mut info: SHQUERYRBINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of_val(&info) as _;
    if unsafe { SHQueryRecycleBinW(std::ptr::null(), &mut info) } < 0 {
        return None;
    }
    Some((
        info.i64NumItems.try_into().ok()?,
        info.i64Size.try_into().ok()?,
    ))
}

fn discord_process(pid: u32) -> bool {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        ok != 0
            && String::from_utf16_lossy(&buf[..len as usize])
                .rsplit('\\')
                .next()
                .is_some_and(|s| {
                    ["Discord.exe", "DiscordCanary.exe", "DiscordPTB.exe"]
                        .iter()
                        .any(|name| name.eq_ignore_ascii_case(s))
                })
    }
}
// No client API, capture stream, account data or recording. Windows reports
// active endpoint sessions even when a call is silent or locally muted.
pub(super) fn discord() -> [Option<bool>; 2] {
    use windows::{
        core::Interface,
        Win32::{Media::Audio::*, System::Com::*},
    };
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return [None; 2];
        }
        let result = (|| {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER).ok()?;
            let endpoints = devices.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE).ok()?;
            let mut active = [None; 2];
            for index in 0..endpoints.GetCount().ok()?.min(64) {
                let Ok(device) = endpoints.Item(index) else {
                    continue;
                };
                let Ok(endpoint) = device.cast::<IMMEndpoint>() else {
                    continue;
                };
                let Ok(flow) = endpoint.GetDataFlow() else {
                    continue;
                };
                let i = usize::from(flow == eCapture);
                if active[i] == Some(true) {
                    continue;
                }
                let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                    continue;
                };
                let Ok(sessions) = manager.GetSessionEnumerator() else {
                    continue;
                };
                let Ok(count) = sessions.GetCount() else {
                    continue;
                };
                active[i] = Some(false);
                for n in 0..count.min(256) {
                    let Ok(session) = sessions.GetSession(n) else {
                        continue;
                    };
                    if session.GetState().ok() != Some(AudioSessionStateActive) {
                        continue;
                    }
                    let Ok(control) = session.cast::<IAudioSessionControl2>() else {
                        continue;
                    };
                    if control.GetProcessId().ok().is_some_and(discord_process) {
                        active[i] = Some(true);
                        break;
                    }
                }
            }
            Some(active)
        })();
        CoUninitialize();
        result.unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Game {
    pub id: u32,
    pub name: String,
    pub minutes: Option<u32>,
    pub(super) last: u64,
}

fn steam_dir() -> Option<(PathBuf, u32)> {
    unsafe {
        let mut path = [0u16; 1024];
        let mut len = std::mem::size_of_val(&path) as u32;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Valve\Steam"),
            w!("SteamPath"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            path.as_mut_ptr().cast(),
            &mut len,
        ) != 0
        {
            return None;
        }
        let root = String::from_utf16_lossy(&path[..path.iter().position(|v| *v == 0)?]);
        let mut uid = 0u32;
        let mut size = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Valve\Steam\ActiveProcess"),
            w!("ActiveUser"),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut uid as *mut u32).cast(),
            &mut size,
        );
        Some((local_dir(&root)?, uid))
    }
}
fn local_dir(raw: &str) -> Option<PathBuf> {
    let p = PathBuf::from(raw.replace("\\\\", "\\"));
    if !matches!(p.components().next(),Some(std::path::Component::Prefix(k)) if matches!(k.kind(),std::path::Prefix::Disk(_)))
        || !p.is_absolute()
    {
        return None;
    }
    let root = crate::layer::wide(&format!("{}:\\", &raw[..1]));
    (unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) } == 3)
        .then_some(p)
}
fn read(path: &Path, max: u64) -> Option<String> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > max {
        return None;
    }
    let mut text = String::new();
    file.take(max).read_to_string(&mut text).ok()?;
    Some(text)
}
// KeyValues files generated by Steam use one quoted key or key/value per line.
// Only fields below the apps/<id> section are accepted as play-time metadata.
fn pairs(raw: &str) -> impl Iterator<Item = (&str, Option<&str>)> {
    raw.lines().filter_map(|line| {
        let line = line.trim();
        if line == "}" {
            return Some(("}", None));
        }
        let (key, tail) = line.strip_prefix('"')?.split_once('"')?;
        Some((
            key,
            tail.trim()
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"')),
        ))
    })
}
fn times(raw: &str) -> HashMap<u32, (u64, Option<u32>)> {
    let mut stack = Vec::new();
    let mut out = HashMap::new();
    for (key, value) in pairs(raw) {
        let Some(value) = value else {
            if key == "}" {
                stack.pop();
            } else if stack.len() < 64 {
                stack.push(key)
            } else {
                break;
            }
            continue;
        };
        let [.., apps, game] = stack.as_slice() else {
            continue;
        };
        if !apps.eq_ignore_ascii_case("apps") {
            continue;
        }
        let Ok(id) = game.parse::<u32>() else {
            continue;
        };
        if key.eq_ignore_ascii_case("Playtime") {
            out.entry(id).or_insert((0, None)).1 = value.parse().ok()
        }
        if key.eq_ignore_ascii_case("LastPlayed") {
            out.entry(id).or_insert((0, None)).0 = value.parse().unwrap_or_default()
        }
    }
    out
}
fn manifest(raw: &str, expected: u32, times: &HashMap<u32, (u64, Option<u32>)>) -> Option<Game> {
    let mut id = 0;
    let mut name = None;
    let mut last = 0;
    for (key, value) in pairs(raw) {
        let Some(v) = value else {
            if key == "}" {
                break;
            };
            continue;
        };
        match key {
            "appid" => id = v.parse().ok()?,
            "name" => name = Some(v.chars().take(120).collect::<String>()),
            "LastPlayed" => last = v.parse().unwrap_or_default(),
            _ => {}
        }
    }
    if id == 0 || id != expected || id == 228980 {
        return None;
    }
    let (active, minutes) = times.get(&id).copied().unwrap_or_default();
    Some(Game {
        id,
        name: name.filter(|n| !n.is_empty())?,
        last: if active > 0 { active } else { last },
        minutes,
    })
}
pub(super) fn games() -> Vec<Game> {
    let Some((root, uid)) = steam_dir() else {
        return Vec::new();
    };
    let raw = read(&root.join("steamapps/libraryfolders.vdf"), 1024 * 1024).unwrap_or_default();
    let mut dirs = vec![root.clone()];
    for dir in pairs(&raw)
        .filter(|(k, _)| *k == "path")
        .filter_map(|(_, v)| local_dir(v?))
        .take(20)
    {
        if !dirs.contains(&dir) {
            dirs.push(dir)
        }
    }
    let times = if uid > 0 {
        read(
            &root.join(format!("userdata/{uid}/config/localconfig.vdf")),
            16 * 1024 * 1024,
        )
        .map(|s| times(&s))
        .unwrap_or_default()
    } else {
        HashMap::new()
    };
    let mut games = Vec::new();
    for path in dirs {
        let Ok(files) = path.join("steamapps").read_dir() else {
            continue;
        };
        for file in files.flatten().take(4096) {
            let path = file.path();
            let Some(id) = path.file_name().and_then(|name| {
                name.to_str()?
                    .strip_prefix("appmanifest_")?
                    .strip_suffix(".acf")?
                    .parse()
                    .ok()
            }) else {
                continue;
            };
            if let Some(game) = read(&path, 512 * 1024).and_then(|s| manifest(&s, id, &times)) {
                games.push(game)
            }
        }
    }
    games.sort_by_key(|g| (std::cmp::Reverse(g.last), g.id));
    let mut ids = std::collections::BTreeSet::new();
    games.retain(|g| ids.insert(g.id));
    // Keep only the two visible leaderboards in recurring worker snapshots.
    let mut top: Vec<_> = games
        .iter()
        .filter(|g| g.minutes.is_some_and(|v| v > 0))
        .collect();
    top.sort_by_key(|g| std::cmp::Reverse(g.minutes));
    let best = top.iter().take(3).map(|g| g.id).collect::<Vec<_>>();
    let mut n = 0;
    games.retain(|g| {
        n += 1;
        n <= 3 || best.contains(&g.id)
    });
    games
}
#[test]
fn steam_fields_bound_to_app_and_user() {
    let data=times("\"apps\"\n{\n\"570\"\n{\n\"Playtime\" \"123\"\n\"LastPlayed\" \"789\"\n}\n}\n\"Playtime\" \"0\"");
    let raw = "\"appid\" \"570\"\n\"name\" \"Dota 2\"\n\"LastPlayed\" \"123\"";
    let g = manifest(raw, 570, &data).unwrap();
    assert_eq!((g.minutes, g.last), (Some(123), 789));
    assert!(manifest(raw, 571, &data).is_none());
    assert!(local_dir(r"\\example\remote").is_none());
}

#[test]
#[ignore = "read-only smoke test of Windows metadata"]
fn local_metadata() {
    let g = games();
    assert!(g.len() <= 6 && g.iter().all(|v| v.id > 0));
    let d = discord();
    let b = bin();
    eprintln!("Steam games: {}, with playtime: {}. Discord endpoint states available: {:?}. Recycle bin available: {}",g.len(),g.iter().filter(|v|v.minutes.is_some()).count(),d.map(|v|v.is_some()),b.is_some());
}
