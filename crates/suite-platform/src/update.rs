//! The latest release of a GitHub repository. One HTTPS GET, nothing sent but the agent's name.

/// Tag and web page of the latest release of `repo` ("owner/name"). Blocks for up to 30 s: call it on a thread.
pub fn latest_release(repo: &str, agent: &str) -> Result<(String, String), String> {
    let (status, body) = crate::sys::https_get("api.github.com", &format!("/repos/{repo}/releases/latest"), agent)?;
    match status {
        200 => {}
        404 => return Err("No release has been published yet.".into()),
        403 | 429 => return Err("GitHub is limiting requests right now. Try again later.".into()),
        s => return Err(format!("GitHub answered with HTTP {s}.")),
    }
    let tag = json_string(&body, "tag_name").ok_or("The reply had no version in it.")?;
    Ok((tag, release_page(repo, json_string(&body, "html_url"))))
}

/// The page goes to the browser, so anything that isn't on GitHub becomes the page of all releases.
fn release_page(repo: &str, url: Option<String>) -> String {
    url.filter(|u| u.starts_with("https://github.com/") && !u.contains(|c: char| c == '"' || c.is_whitespace() || c.is_control()))
        .unwrap_or_else(|| format!("https://github.com/{repo}/releases/latest"))
}

/// Is release tag `latest` ("v1.2.3") newer than `current` ("1.2.0")?
pub fn is_newer(latest: &str, current: &str) -> bool {
    fn parts(v: &str) -> Vec<u64> {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let core = v.split(['-', '+']).next().unwrap_or("");
        core.split('.').map(|p| p.parse().unwrap_or(0)).collect()
    }
    let (mut a, mut b) = (parts(latest), parts(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// The string value of the first `"key": "..."` in a JSON text. Enough for a version and an address.
fn json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let rest = json[json.find(&needle)? + needle.len()..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('\u{fffd}'));
                }
                c @ ('"' | '\\' | '/') => out.push(c),
                _ => out.push(' '),
            },
            c => out.push(c),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newer_versions() {
        assert!(is_newer("v0.3.1", "0.3.0"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(is_newer("v0.10.0", "0.9.0"));
        assert!(!is_newer("v0.3.0", "0.3.0"));
        assert!(!is_newer("0.3", "0.3.0"));
        assert!(!is_newer("v0.2.9", "0.3.0"));
        assert!(!is_newer("v0.3.0-beta", "0.3.0"));
    }

    #[test]
    fn reads_the_reply() {
        let j = r#"{"url":"x","html_url":"https:\/\/github.com/a/b/releases/tag/v1.2.0","id":1,"tag_name" : "v1.2.0"}"#;
        let page = "https://github.com/a/b/releases/tag/v1.2.0";
        assert_eq!(json_string(j, "tag_name").as_deref(), Some("v1.2.0"));
        assert_eq!(release_page("a/b", json_string(j, "html_url")), page);
        for bad in [r"C:\Windows\System32\calc.exe", "https://github.com.evil.example/x", "https://github.com/a b"] {
            assert_eq!(release_page("a/b", Some(bad.into())), "https://github.com/a/b/releases/latest");
        }
    }

    /// Network: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn fetches_a_real_release() {
        let (tag, page) = latest_release("microsoft/terminal", "suite-platform-test").unwrap();
        assert!(tag.starts_with('v'), "{tag}");
        assert!(page.starts_with("https://github.com/microsoft/terminal/releases/"), "{page}");
        assert!(latest_release("microsoft/this-repo-does-not-exist", "suite-platform-test").is_err());
    }
}
