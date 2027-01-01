//! Run with the normal test suite. No network, running Explorer or installed Neon needed.
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use syn::{
    ext::IdentExt,
    visit::{self, Visit},
    Item, UseTree,
};

const ROOT: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn cargo_dependency_boundaries() {
    // Metadata includes target-specific, build, dev and renamed dependencies.
    let output = Command::new(env!("CARGO"))
        .current_dir(ROOT)
        .args([
            "metadata",
            "--offline",
            "--locked",
            "--format-version=1",
            "--no-deps",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let graph: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    for package in graph["packages"].as_array().unwrap() {
        let name = package["name"].as_str().unwrap();
        let allowed: &[&str] = match name {
            "neon-core" => &["chrono", "regex", "serde", "serde_json"],
            "neon-settings" => &["neon-core", "serde", "serde_json"],
            "neon-platform" => &["neon-core", "rustfft", "windows", "windows-sys"],
            "neon-tokyo" => &[
                "neon-core",
                "neon-settings",
                "neon-platform",
                "chrono",
                "regex",
                "serde",
                "serde_json",
                "fontdue",
                "tiny-skia",
                "windows",
                "windows-sys",
            ],
            _ => panic!("Assign {name} an architectural role before adding it"),
        };
        for dependency in package["dependencies"].as_array().unwrap() {
            let dep = dependency["name"].as_str().unwrap();
            if name == "neon-tokyo" && dep == "embed-manifest" {
                assert_eq!(dependency["kind"], "build");
                assert!(!dependency["path"].is_string());
                continue;
            }
            if name == "neon-tokyo" && dep == "syn" && dependency["kind"] == "dev" {
                continue;
            }
            assert!(
                allowed.contains(&dep),
                "forbidden dependency: {name} -> {dep}"
            );
            assert_eq!(
                dependency["path"].is_string(),
                dep.starts_with("neon-"),
                "unexpected source for {dep}"
            );
        }
    }
}

// Inspect syntax, not comments, quoted examples or UI labels.
struct Boundary<'a> {
    path: &'a Path,
    core: bool,
    outside_app: bool,
}
impl Boundary<'_> {
    fn check(&self, parent: &str, name: &str) {
        let name = name.strip_prefix("r#").unwrap_or(name);
        if self.path.starts_with(Path::new(ROOT).join("src")) {
            assert_ne!(
                name,
                "QueryFullProcessImageNameW",
                "{} must use neon_platform::process",
                self.path.display()
            );
            // Lock-screen fallback already runs in a dedicated worker.
            if !self.path.ends_with("launch.rs") && !self.path.ends_with("lock_art.rs") {
                assert!(
                    !matches!(
                        name,
                        "ShellExecuteW" | "ShellExecuteExW" | "ShellExecuteA" | "ShellExecuteExA"
                    ),
                    "{} must use the asynchronous launch service",
                    self.path.display()
                );
            }
        }
        let io = parent == "std"
            && matches!(
                name,
                "fs" | "net" | "process" | "env" | "thread" | "time" | "os" | "*"
            );
        let reverse = matches!(parent, "crate" | "super") && name == "app";
        assert!(
            !(self.core && io || self.outside_app && reverse),
            "{} cannot depend on {parent}::{name}",
            self.path.display()
        );
    }

    fn check_alias(&self, name: &str) {
        assert!(
            !(self.core && name == "std" || self.outside_app && matches!(name, "crate" | "super")),
            "{} cannot alias {name}",
            self.path.display()
        );
    }

    fn import(&self, parent: &str, tree: &UseTree) {
        match tree {
            UseTree::Group(g) => {
                for item in &g.items {
                    self.import(parent, item);
                }
            }
            UseTree::Path(p) => {
                let name = p.ident.unraw().to_string();
                self.check(parent, &name);
                self.import(&name, &p.tree);
            }
            UseTree::Name(n) => self.check(parent, &n.ident.to_string()),
            UseTree::Rename(n) => {
                let name = n.ident.unraw().to_string();
                self.check(parent, &name);
                self.check_alias(if name == "self" { parent } else { &name });
            }
            UseTree::Glob(_) => self.check(parent, "*"),
        }
    }
}
impl<'ast> Visit<'ast> for Boundary<'_> {
    fn visit_item_extern_crate(&mut self, node: &'ast syn::ItemExternCrate) {
        if node.rename.is_some() {
            self.check_alias(&node.ident.unraw().to_string());
        }
    }
    fn visit_item_use(&mut self, node: &'ast syn::ItemUse) {
        self.import("", &node.tree);
    }
    fn visit_path(&mut self, path: &'ast syn::Path) {
        let mut last = String::new();
        for segment in &path.segments {
            let name = segment.ident.unraw().to_string();
            self.check(&last, &name);
            last = name;
        }
        visit::visit_path(self, path);
    }
    fn visit_attribute(&mut self, attr: &'ast syn::Attribute) {
        assert!(
            !attr.path().is_ident("path"),
            "use conventional modules: {}",
            self.path.display()
        );
        visit::visit_attribute(self, attr);
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        assert!(
            !node
                .path
                .segments
                .last()
                .is_some_and(|s| s.ident.unraw() == "include"),
            "source inclusion in {}",
            self.path.display()
        );
        visit::visit_macro(self, node);
    }
}

#[test]
fn core_rejects_root_aliases_globs_and_qualified_source_inclusion() {
    let check = |source: &str| {
        let syntax = syn::parse_file(source).unwrap();
        std::panic::catch_unwind(|| {
            Boundary {
                path: Path::new("core.rs"),
                core: true,
                outside_app: false,
            }
            .visit_file(&syntax)
        })
        .is_err()
    };
    for source in [
        "use std as sys; fn load() { let _ = sys::fs::read(path); }",
        "use std::{self as sys, str};",
        "extern crate std as sys;",
        "use std::*; fn load() { let _ = fs::read(path); }",
        "use ::std::{str, *};",
        "use r#std::r#fs;",
        r#"std::include!("other.rs");"#,
    ] {
        assert!(check(source), "unexpectedly accepted {source}");
    }
    assert!(!check("use std::{collections::BTreeMap as Map, str};"));
}

#[test]
#[should_panic(expected = "cannot depend on std::net")]
fn core_rejects_grouped_imports_even_with_an_alias() {
    Boundary {
        path: Path::new("core.rs"),
        core: true,
        outside_app: false,
    }
    .visit_file(&syn::parse_quote!(
        use std::{net as network, str};
    ));
}

#[test]
#[should_panic(expected = "cannot depend on crate::app")]
fn views_cannot_reenter_the_application() {
    Boundary {
        path: Path::new("view.rs"),
        core: false,
        outside_app: true,
    }
    .visit_file(&syn::parse_quote!(
        fn render() {
            crate::app::run(false);
        }
    ));
}

fn sources(dir: &Path, files: &mut BTreeSet<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, files);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            files.insert(path);
        }
    }
}

fn walk(path: &Path, base: &Path, core: bool, files: &mut BTreeSet<PathBuf>) {
    assert!(
        files.remove(path),
        "duplicate or missing module {}",
        path.display()
    );
    let file = syn::parse_file(&fs::read_to_string(path).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let relative = path.strip_prefix(Path::new(ROOT).join("src")).ok();
    let outside_app = relative.is_some_and(|p| {
        p != Path::new("main.rs") && p != Path::new("app.rs") && !p.starts_with("app")
    });
    Boundary {
        path,
        core,
        outside_app,
    }
    .visit_file(&file);
    if path.ends_with("lib.rs")
        && (core || path.starts_with(Path::new(ROOT).join("crates/neon-settings")))
    {
        assert!(
            file.attrs.iter().any(|a| a.path().is_ident("forbid")
                && a.parse_args::<syn::Ident>()
                    .is_ok_and(|i| i == "unsafe_code")),
            "{} must forbid unsafe code",
            path.display()
        );
    }
    for item in file.items {
        if let Item::Mod(m) = item {
            if m.content.is_none() {
                let child = base.join(m.ident.to_string());
                let flat = child.with_extension("rs");
                let source = if flat.is_file() {
                    flat
                } else {
                    child.join("mod.rs")
                };
                walk(&source, &child, core, files);
            }
        }
    }
}

#[test]
fn module_ownership_and_import_direction() {
    for (tree, entry) in [
        ("src", "main.rs"),
        ("crates/neon-core/src", "lib.rs"),
        ("crates/neon-settings/src", "lib.rs"),
        ("crates/neon-platform/src", "lib.rs"),
    ] {
        let dir = Path::new(ROOT).join(tree);
        let mut files = BTreeSet::new();
        sources(&dir, &mut files);
        walk(
            &dir.join(entry),
            &dir,
            tree == "crates/neon-core/src",
            &mut files,
        );
        assert!(files.is_empty(), "unreachable source files: {files:?}");
    }
}
