//! Resolve the stable tag without consuming the shared anonymous API quota.
use super::{
    fetch, inspect_for, version, Endpoint, Problem, ReleaseInfo, CURRENT, INVALID, NETWORK,
    TAG_PREFIX,
};

pub(super) fn latest() -> Result<Option<ReleaseInfo>, Problem> {
    discover(version(CURRENT).ok_or(INVALID)?, fetch)
}

pub(super) fn discover(
    current: [u32; 3],
    mut get: impl FnMut(Endpoint<'_>) -> Option<Vec<u8>>,
) -> Result<Option<ReleaseInfo>, Problem> {
    if let Some(location) = get(Endpoint::LatestTag) {
        let tag = std::str::from_utf8(&location)
            .ok()
            .and_then(|s| s.strip_prefix(TAG_PREFIX))
            .ok_or(INVALID)?;
        let remote = version(tag).ok_or(INVALID)?;
        if remote <= current {
            return Ok(None);
        }
        // Pin both files to the same tag even if Latest changes mid-download.
        // A malformed document is a hard failure, not a reason to switch sources.
        if let Some(bytes) = get(Endpoint::Manifest(tag)) {
            return inspect_for(&bytes, current, Some(tag));
        }
    }
    // Older releases have no manifest. Also tolerate a missing redirect.
    inspect_for(&get(Endpoint::Api).ok_or(NETWORK)?, current, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::updates::{digest, Job, EXE, RECHECK};

    fn location(tag: &str) -> Vec<u8> {
        format!("{TAG_PREFIX}{tag}").into_bytes()
    }

    fn manifest(tag: &str) -> Vec<u8> {
        let sha = digest(b"MZ test")
            .unwrap()
            .map(|b| format!("{b:02x}"))
            .join("");
        serde_json::to_vec(&serde_json::json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets":[{"name":EXE,"size":7,"digest":format!("sha256:{sha}")}]
        }))
        .unwrap()
    }

    #[test]
    fn check_and_install_recheck_do_not_need_the_api() {
        let check = |tag: &str| {
            discover([1, 10, 7], |endpoint| match endpoint {
                Endpoint::LatestTag => Some(location(tag)),
                Endpoint::Manifest(found) => {
                    assert_eq!(found, tag);
                    Some(manifest(tag))
                }
                Endpoint::Api => panic!("checking or installing consumed API quota"),
                Endpoint::Setup(_) => panic!("unexpected download"),
            })
            .unwrap()
        };
        let selected = check("v1.10.9").unwrap();
        assert!(selected.verified(b"MZ test"));
        let install = Job::Install(selected);
        assert!(matches!(
            install.resolve(check("v1.10.9"), |_| Err("staged")),
            Err("staged")
        ));
        assert!(matches!(
            install.resolve(check("v1.10.10"), |_| panic!()),
            Err(RECHECK)
        ));
    }

    #[test]
    fn no_followup_requests_for_installed_or_older_version() {
        for tag in ["v1.10.8", "v1.10.9"] {
            assert_eq!(
                discover([1, 10, 9], |endpoint| {
                    assert!(matches!(endpoint, Endpoint::LatestTag));
                    Some(location(tag))
                }),
                Ok(None)
            );
        }
    }

    #[test]
    fn missing_metadata_falls_back_once_and_both_offline_is_an_error() {
        for redirect in [true, false] {
            let result = discover([1, 10, 7], |endpoint| match endpoint {
                Endpoint::LatestTag => redirect.then(|| location("v1.10.8")),
                Endpoint::Manifest(_) => None,
                Endpoint::Api => Some(manifest("v1.10.8")),
                Endpoint::Setup(_) => panic!(),
            });
            assert_eq!(result.unwrap().unwrap().tag, "v1.10.8");
        }
        assert_eq!(discover([1, 10, 7], |_| None), Err(NETWORK));
    }

    #[test]
    fn bad_redirect_or_manifest_cannot_trigger_an_alternate_install() {
        for redirect in [
            location("v1.2.3/../x"),
            location("v2.0.0-beta"),
            b"https://example.org/v9.0.0".to_vec(),
        ] {
            assert_eq!(
                discover([1, 0, 0], |endpoint| {
                    assert!(matches!(endpoint, Endpoint::LatestTag));
                    Some(redirect.clone())
                }),
                Err(INVALID)
            );
        }
        for data in [manifest("v1.10.8"), manifest("v2.0.0"), b"{}".to_vec()] {
            assert_eq!(
                discover([1, 10, 8], |endpoint| match endpoint {
                    Endpoint::LatestTag => Some(location("v1.10.9")),
                    Endpoint::Manifest(_) => Some(data.clone()),
                    _ => panic!(),
                }),
                Err(INVALID)
            );
        }
    }
}
