//! Where to read more about an app that has an update: its page in the desktop's software centre (an AppStream
//! component ID, opened as `appstream://ID` by GNOME Software or KDE Discover) and its homepage. `check --json`
//! adds them to each update as "appstream" and "homepage"; a window shows a "More info" button for either.
//!
//! The AppStream IDs come from the distribution's catalogue (the files GNOME Software and Discover read), so only
//! packages that are apps get one, not libraries. Nothing is fetched from the network.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use serde_json::Value;

/// An app in the catalogue: its component ID and homepage.
#[derive(Clone, Debug, Default, PartialEq)]
struct Component {
    id: String,
    homepage: Option<String>,
}

/// The distribution's catalogue of apps, by package name. Read once per run, only when a system update asks.
fn by_package() -> &'static HashMap<String, Component> {
    static INDEX: OnceLock<HashMap<String, Component>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut index = HashMap::new();
        // Fedora, openSUSE and Arch: AppStream XML. Debian and Ubuntu: DEP-11 YAML.
        let dirs = [
            "/usr/share/swcatalog/xml",
            "/var/lib/swcatalog/xml",
            "/var/cache/swcatalog/xml",
            "/usr/share/app-info/xmls",
            "/var/cache/app-info/xmls",
            "/var/lib/swcatalog/yaml",
            "/usr/share/swcatalog/yaml",
            "/var/lib/app-info/yaml",
        ];
        for dir in dirs {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            let mut files: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            files.sort();
            for f in files {
                let Some(text) = read_maybe_gz(&f) else { continue };
                let name = f.to_string_lossy();
                let found =
                    if name.contains(".yml") || name.contains(".yaml") { scan_yaml(&text) } else { scan_xml(&text) };
                for (pkg, c) in found {
                    index.entry(pkg).or_insert(c);
                }
            }
        }
        index
    })
}

fn read_maybe_gz(f: &Path) -> Option<String> {
    if f.extension().is_some_and(|x| x == "gz") {
        let o =
            std::process::Command::new("gzip").arg("-dc").arg(f).stderr(std::process::Stdio::null()).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).into_owned())
    } else if f.extension().is_some_and(|x| x == "xml" || x == "yml" || x == "yaml") {
        std::fs::read_to_string(f).ok()
    } else {
        None
    }
}

/// What can safely be part of `appstream://ID` and a command line: letters, digits, `.`, `_`, `-`.
fn plain_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && !s.starts_with(['-', '.'])
        && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

fn https(s: &str) -> Option<String> {
    let s = s.trim();
    (s.starts_with("https://") && s.len() < 2048 && !s.chars().any(|c| c.is_whitespace() || c.is_control()))
        .then(|| s.to_string())
}

fn between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = s.find(open)? + open.len();
    let b = s[a..].find(close)? + a;
    Some(&s[a..b])
}

fn xml_text(s: &str) -> String {
    s.trim()
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Apps in an AppStream XML catalogue: (package name, component), for desktop applications only.
fn scan_xml(text: &str) -> Vec<(String, Component)> {
    let mut out = vec![];
    let mut rest = text;
    while let Some(start) = rest.find("<component") {
        let after = &rest[start..];
        // `<components>`, the catalogue's root, starts the same way.
        if !after["<component".len()..].starts_with([' ', '>', '\n', '\t']) {
            rest = &after["<component".len()..];
            continue;
        }
        let Some(end) = after.find("</component>") else { break };
        let comp = &after[..end];
        rest = &after[end + "</component>".len()..];
        let open = &comp[..comp.find('>').unwrap_or(0)];
        if !(open.contains("type=\"desktop\"") || open.contains("type=\"desktop-application\"")) {
            continue;
        }
        let (Some(id), Some(pkg)) =
            (between(comp, "<id>", "</id>").map(xml_text), between(comp, "<pkgname>", "</pkgname>").map(xml_text))
        else {
            continue;
        };
        if !plain_id(&id) || !plain_id(&pkg) {
            continue;
        }
        let homepage = between(comp, "<url type=\"homepage\">", "</url>").map(xml_text).and_then(|u| https(&u));
        out.push((pkg, Component { id, homepage }));
    }
    out
}

/// Apps in a DEP-11 YAML catalogue (Debian, Ubuntu): documents separated by `---`.
fn scan_yaml(text: &str) -> Vec<(String, Component)> {
    let mut out = vec![];
    for doc in text.split("\n---") {
        let field = |k: &str| {
            doc.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().trim_matches(['\'', '"']).to_string())
        };
        if field("Type: ").as_deref() != Some("desktop-application") {
            continue;
        }
        let (Some(id), Some(pkg)) = (field("ID: "), field("Package: ")) else { continue };
        if !plain_id(&id) || !plain_id(&pkg) {
            continue;
        }
        let homepage = doc.lines().find_map(|l| l.trim_start().strip_prefix("homepage: ")).and_then(https);
        out.push((pkg, Component { id, homepage }));
    }
    out
}

/// A vendor's own page (from repos/vendors.toml), for its package.
fn vendor_homepage(package: &str) -> Option<String> {
    let v = crate::repos::vendors().into_iter().find(|v| v.package == package)?;
    // The first link is the vendor's own page for it ("google.com/chrome", "microsoft.com/edge").
    https(&format!("https://{}", v.links.first()?))
}

/// Homebrew's page of a formula ("python@3.14") or a cask ("cask:NAME"); one from a tap has none.
fn brew_page(id: &str) -> Option<String> {
    let (kind, name) = id.strip_prefix("cask:").map_or(("formula", id), |c| ("cask", c));
    let plain = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "._-+@".contains(c));
    plain.then(|| format!("https://formulae.brew.sh/{kind}/{name}"))
}

/// The AppStream ID and homepage of one update from `plugin`.
fn lookup(plugin: &str, id: &str) -> (Option<String>, Option<String>) {
    let name = id.split_whitespace().next().unwrap_or("");
    if plugin == "brew" {
        return (None, brew_page(name));
    }
    if !plain_id(name) {
        return (None, None);
    }
    match plugin {
        "system" => match by_package().get(name) {
            Some(c) => (Some(c.id.clone()), c.homepage.clone().or_else(|| vendor_homepage(name))),
            None => (None, vendor_homepage(name)),
        },
        "flatpak" => (Some(name.to_string()), None),
        "snap" => (None, https(&format!("https://snapcraft.io/{name}"))),
        "uv" | "pipx" => (None, https(&format!("https://pypi.org/project/{name}/"))),
        "npm" | "pnpm" | "bun" => (None, https(&format!("https://www.npmjs.com/package/{name}"))),
        "cargo" => (None, https(&format!("https://crates.io/crates/{name}"))),
        "github-release" => (None, crate::apps::homepage(name)),
        _ => (None, None),
    }
}

/// Adds "appstream" and "homepage" to every update in a plugin's `check` answer, where they are known.
pub fn add_pages(plugin: &str, result: &mut Value) {
    let Some(rows) = result.get_mut("updates").and_then(Value::as_array_mut) else { return };
    for r in rows {
        let Some(id) = r.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
        let (appstream, homepage) = lookup(plugin, &id);
        if let Some(obj) = r.as_object_mut() {
            if let Some(a) = appstream {
                obj.insert("appstream".into(), Value::String(a));
            }
            if let Some(h) = homepage {
                obj.insert("homepage".into(), Value::String(h));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_catalogue() {
        let xml = r#"<components>
<component type="desktop"><id>org.mozilla.firefox</id><pkgname>firefox</pkgname>
<url type="homepage">https://www.mozilla.org</url></component>
<component type="addon"><id>org.x.plugin</id><pkgname>x-plugin</pkgname></component>
<component type="desktop-application"><id>org.gnome.Nautilus</id><pkgname>nautilus</pkgname>
<url type="homepage">http://insecure.example</url></component>
<component type="desktop"><id>bad id</id><pkgname>bad</pkgname></component>
</components>"#;
        let got = scan_xml(xml);
        assert_eq!(got.len(), 2);
        assert_eq!(
            got[0],
            (
                "firefox".into(),
                Component { id: "org.mozilla.firefox".into(), homepage: Some("https://www.mozilla.org".into()) }
            )
        );
        assert_eq!(got[1], ("nautilus".into(), Component { id: "org.gnome.Nautilus".into(), homepage: None }));
    }

    #[test]
    fn yaml_catalogue() {
        let yaml = "File: DEP-11\n---\nType: desktop-application\nID: org.gnome.Calculator\nPackage: gnome-calculator\nUrl:\n  homepage: https://apps.gnome.org/Calculator\n---\nType: addon\nID: x\nPackage: y\n";
        let got = scan_yaml(yaml);
        assert_eq!(
            got,
            vec![(
                "gnome-calculator".into(),
                Component {
                    id: "org.gnome.Calculator".into(),
                    homepage: Some("https://apps.gnome.org/Calculator".into())
                }
            )]
        );
    }

    #[test]
    fn pages_by_source() {
        assert_eq!(lookup("flatpak", "com.spotify.Client"), (Some("com.spotify.Client".into()), None));
        assert_eq!(lookup("uv", "ruff").1.as_deref(), Some("https://pypi.org/project/ruff/"));
        assert_eq!(lookup("cargo", "ripgrep").1.as_deref(), Some("https://crates.io/crates/ripgrep"));
        assert_eq!(lookup("npm", "--evil"), (None, None));
        assert_eq!(lookup("uv", "a/../b"), (None, None));
        assert_eq!(lookup("system", "anydesk").1.as_deref(), Some("https://anydesk.com"));
        let mut v = serde_json::json!({"updates": [{"id": "ruff"}, {"name": "no id"}]});
        add_pages("uv", &mut v);
        assert_eq!(v["updates"][0]["homepage"], "https://pypi.org/project/ruff/");
        assert!(v["updates"][1].get("homepage").is_none());
    }
}

#[cfg(test)]
mod machine_tests {
    /// On a machine with the distribution's catalogue (Fedora here): real packages map to their app pages.
    #[test]
    fn this_machines_catalogue() {
        if !std::path::Path::new("/usr/share/swcatalog/xml/fedora.xml.gz").exists() {
            return;
        }
        let t = std::time::Instant::now();
        let idx = super::by_package();
        eprintln!("catalogue: {} apps in {:?}", idx.len(), t.elapsed());
        assert_eq!(idx.get("firefox").map(|c| c.id.as_str()), Some("org.mozilla.firefox"));
        assert!(idx.get("glibc").is_none(), "a library has no app page");
    }

    #[test]
    fn homebrew_has_a_page_for_its_own_only() {
        assert_eq!(super::brew_page("python@3.14").as_deref(), Some("https://formulae.brew.sh/formula/python@3.14"));
        assert_eq!(super::brew_page("cask:font-inter").as_deref(), Some("https://formulae.brew.sh/cask/font-inter"));
        assert_eq!(super::brew_page("user/tap/tool"), None);
    }
}
