//! Build-time static prerendering of every route into the GitHub Pages
//! artifact.
//!
//! `dx build @client --web --release` emits a client-only SPA shell: a splash
//! screen, an empty `#main`, and the wasm bootstrap tags. Crawlers see no
//! content, and deep links (`/docs`, `/plugins`, …) have no files on GitHub
//! Pages and fall through to the 404 page.
//!
//! This module renders every route with `dioxus-ssr` using the same
//! components as the client and writes `<route>/index.html` files next to the
//! shell. The client then mounts over the prerendered markup when the wasm
//! boots (see the boot script in `index.html`).
//!
//! Run it with:
//!
//! ```bash
//! cargo run --features prerender --bin companion-landing-page -- \
//!   --prerender target/dx/companion-landing-page/release/web/public
//! ```
//!
//! Pass `--shell <path>` to render from a pristine copy of the dx-built
//! `index.html` (the output overwrites `index.html`).

use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use dioxus::prelude::*;

use crate::seo::{self, SeoMeta};

const DEFAULT_PUBLIC_DIR: &str = "target/dx/companion-landing-page/release/web/public";

/// Parsed command-line options.
#[derive(Clone, Debug)]
struct Options {
    /// The deploy artifact directory (contains `index.html` and `assets/`).
    public_dir: PathBuf,
    /// The dx-built HTML shell to use as the template for every page.
    shell: PathBuf,
}

/// Entry point for `--prerender`. Returns the process exit code.
pub fn run() -> i32 {
    let options = match parse_args(std::env::args().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("prerender: {message}");
            eprintln!("usage: companion-landing-page --prerender <public-dir> [--shell <html>]");
            return 2;
        }
    };

    match prerender(&options) {
        Ok(summary) => {
            for line in summary {
                println!("{line}");
            }
            0
        }
        Err(message) => {
            eprintln!("prerender: {message}");
            1
        }
    }
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut public_dir: Option<PathBuf> = None;
    let mut shell: Option<PathBuf> = None;

    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--prerender" => {
                // `--prerender <dir>`; a bare `--prerender` followed by a
                // flag (or nothing) leaves the positional/default handling
                // below in charge.
                if let Some(next) = args.peek() {
                    if !next.starts_with("--") {
                        public_dir = Some(PathBuf::from(args.next().unwrap()));
                    }
                }
            }
            "--shell" => {
                let value = args.next().ok_or("--shell needs a value")?;
                shell = Some(PathBuf::from(value));
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}"));
            }
            other => {
                if public_dir.is_none() {
                    public_dir = Some(PathBuf::from(other));
                }
            }
        }
    }

    let public_dir = public_dir.unwrap_or_else(|| PathBuf::from(DEFAULT_PUBLIC_DIR));
    let shell = shell.unwrap_or_else(|| public_dir.join("index.html"));
    Ok(Options { public_dir, shell })
}

/// Render every route, plus the 404 page and the sitemap, into the deploy
/// artifact. Returns human-readable lines describing what was written.
fn prerender(options: &Options) -> Result<Vec<String>, String> {
    let shell = fs::read_to_string(&options.shell)
        .map_err(|error| format!("cannot read shell {}: {error}", options.shell.display()))?;
    if shell.contains("<div id=\"prerender\">") {
        return Err(format!(
            "shell {} already contains prerendered content — pass the pristine dx-built index.html via --shell",
            options.shell.display()
        ));
    }

    let assets = AssetIndex::scan(&options.public_dir);
    let stylesheet_links = assets.stylesheet_links();
    let manifest_dir = env!("CARGO_MANIFEST_DIR");

    let mut summary = Vec::new();
    let mut outputs: Vec<PathBuf> = Vec::new();

    for path in seo::prerender_paths() {
        let body = render_path(&path)?;
        let body = assets.rewrite_body_assets(&body, manifest_dir);
        if body.trim().is_empty() {
            return Err(format!("SSR rendered an empty body for {path}"));
        }
        if body.contains(manifest_dir) {
            return Err(format!(
                "unrewritten local asset path in the rendered body for {path}"
            ));
        }

        let meta = seo::seo_for_path(&path);
        let html = build_page(&shell, &meta, &body, &stylesheet_links)?;
        let output = output_path(&options.public_dir, &path);
        write_output(&output, &html)?;
        summary.push(format!("prerendered {path} -> {}", output.display()));
        outputs.push(output);
    }

    // GitHub Pages serves 404.html (with status 404) for unknown paths; give
    // it the rendered NotFound page and a noindex robots tag.
    let body = render_path("/404")?;
    let body = assets.rewrite_body_assets(&body, manifest_dir);
    let meta = seo::seo_for_path("/404");
    let html = build_page(&shell, &meta, &body, &stylesheet_links)?;
    let output = options.public_dir.join("404.html");
    write_output(&output, &html)?;
    summary.push(format!("prerendered 404 -> {}", output.display()));
    outputs.push(output);

    let sitemap_path = options.public_dir.join("sitemap.xml");
    write_output(&sitemap_path, &build_sitemap())?;
    summary.push(format!("wrote sitemap -> {}", sitemap_path.display()));

    // Sanity check: every route output exists and is non-empty.
    for output in &outputs {
        let size = fs::metadata(output)
            .map(|meta| meta.len())
            .map_err(|error| format!("missing output {}: {error}", output.display()))?;
        if size == 0 {
            return Err(format!("empty output {}", output.display()));
        }
    }

    Ok(summary)
}

fn write_output(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    fs::write(path, content).map_err(|error| format!("cannot write {}: {error}", path.display()))
}

/// Output file for a route path: `/` → `<public>/index.html`, `/docs/usage`
/// → `<public>/docs/usage/index.html`.
fn output_path(public_dir: &Path, path: &str) -> PathBuf {
    let trimmed = path.trim_matches('/');
    if trimmed.is_empty() {
        public_dir.join("index.html")
    } else {
        public_dir.join(trimmed).join("index.html")
    }
}

/// Render one route path with the Dioxus router pointed at that path.
fn render_path(path: &str) -> Result<String, String> {
    let history = dioxus::history::MemoryHistory::with_initial_path(path);
    let mut dom = VirtualDom::new(crate::App)
        .with_root_context(Rc::new(history) as Rc<dyn dioxus::history::History>);
    dom.rebuild_in_place();
    Ok(dioxus::ssr::Renderer::new().render(&dom))
}

/// Build a complete page from the shell: replace the SEO head block, add
/// static stylesheet links, and put the rendered body inside `#main`.
fn build_page(
    shell: &str,
    meta: &SeoMeta,
    body: &str,
    stylesheet_links: &str,
) -> Result<String, String> {
    let start = shell
        .find(seo::SEO_START)
        .ok_or_else(|| format!("shell has no `{}` marker", seo::SEO_START))?;
    let end = shell
        .find(seo::SEO_END)
        .ok_or_else(|| format!("shell has no `{}` marker", seo::SEO_END))?;
    if end < start {
        return Err("SEO markers are out of order in the shell".to_string());
    }

    let mut html = String::with_capacity(shell.len() + body.len() + 2048);
    html.push_str(&shell[..start]);
    html.push_str(seo::SEO_START);
    html.push('\n');
    html.push_str(&seo::head_tags(meta));
    if let Some(json_ld) = &meta.json_ld {
        html.push_str("    <script type=\"application/ld+json\">");
        html.push_str(json_ld);
        html.push_str("</script>\n");
    }
    html.push_str("    ");
    html.push_str(seo::SEO_END);
    html.push_str(&shell[end + seo::SEO_END.len()..]);

    if !stylesheet_links.is_empty() {
        let head_end = html
            .find("</head>")
            .ok_or_else(|| "shell has no </head>".to_string())?;
        let mut with_css = String::with_capacity(html.len() + stylesheet_links.len());
        with_css.push_str(&html[..head_end]);
        with_css.push_str(stylesheet_links);
        with_css.push_str(&html[head_end..]);
        html = with_css;
    }

    if !html.contains(seo::MAIN_SLOT) {
        return Err("shell has no `<div id=\"main\"></div>` slot".to_string());
    }
    let replacement = format!("<div id=\"main\"><div id=\"prerender\">{body}</div></div>");
    Ok(html.replacen(seo::MAIN_SLOT, &replacement, 1))
}

fn build_sitemap() -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n",
    );
    for url in seo::sitemap_paths() {
        xml.push_str(&format!(
            "    <url><loc>{}</loc></url>\n",
            seo::escape_html(&url)
        ));
    }
    xml.push_str("</urlset>\n");
    xml
}

/// The files inside `<public_dir>/assets`, stored relative to it with `/`
/// separators (e.g. `icon-dxh123.png`, `video/demo-dxh456.mp4`).
struct AssetIndex {
    files: Vec<String>,
}

impl AssetIndex {
    fn scan(public_dir: &Path) -> Self {
        let root = public_dir.join("assets");
        let mut files = Vec::new();
        collect_files(&root, &root, &mut files);
        files.sort();
        Self { files }
    }

    #[cfg(test)]
    fn from_names(files: Vec<String>) -> Self {
        let mut files = files;
        files.sort();
        Self { files }
    }

    /// Resolve a source asset (e.g. `icon.png`, `video/demo.mp4`) to its
    /// output URL. dx hashes/renames bundled assets, so match the exact
    /// relative path first, then a file with the same stem prefix and
    /// extension anywhere in the assets tree.
    fn find(&self, rel: &str) -> Option<String> {
        if self.files.iter().any(|file| file == rel) {
            return Some(format!("/assets/{rel}"));
        }
        let target = Path::new(rel);
        let stem = target.file_stem()?.to_string_lossy();
        let ext = target.extension()?.to_string_lossy();
        for file in &self.files {
            let candidate = Path::new(file);
            let candidate_stem = candidate
                .file_stem()
                .map(|value| value.to_string_lossy())
                .unwrap_or_default();
            let candidate_ext = candidate
                .extension()
                .map(|value| value.to_string_lossy())
                .unwrap_or_default();
            if candidate_ext == ext && candidate_stem.starts_with(stem.as_ref()) {
                return Some(format!("/assets/{file}"));
            }
        }
        None
    }

    /// Static `<link rel="stylesheet">` tags for the app stylesheets, so the
    /// prerendered page is styled before the wasm boots. Empty when the files
    /// cannot be found (the client still injects them at runtime).
    fn stylesheet_links(&self) -> String {
        let mut links = String::new();
        for rel in ["main.css", "tailwind.css"] {
            match self.find(rel) {
                Some(url) => {
                    links.push_str(&format!(
                        "        <link rel=\"stylesheet\" href=\"{url}\">\n"
                    ));
                }
                None => {
                    eprintln!("prerender: warning: no built asset found for {rel}");
                }
            }
        }
        links
    }

    /// SSR under a plain `cargo run` emits the absolute source path of
    /// `asset!()` files (`{manifest_dir}/assets/<rel>`), because dx has not
    /// patched the binary's asset table. Replace those with the deployed
    /// `/assets/...` URL of the matching output file.
    fn rewrite_body_assets(&self, body: &str, manifest_dir: &str) -> String {
        let manifest_dir = manifest_dir.trim_end_matches('/');
        let mut source_assets = Vec::new();
        collect_files(
            &Path::new(manifest_dir).join("assets"),
            &Path::new(manifest_dir).join("assets"),
            &mut source_assets,
        );
        source_assets.sort();

        let mut out = body.to_string();
        for rel in source_assets {
            let source = format!("{manifest_dir}/assets/{rel}");
            if out.contains(&source) {
                let url = self.find(&rel).unwrap_or_else(|| format!("/assets/{rel}"));
                out = out.replace(&source, &url);
            }
        }
        out
    }
}

/// Recursively collect files under `dir`, stored relative to `root` with `/`
/// separators.
fn collect_files(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_files(root, &path, out);
        } else if let Ok(relative) = path.strip_prefix(root) {
            out.push(relative.to_string_lossy().replace('\\', "/"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_hashed_and_unhashed_assets() {
        let index = AssetIndex::from_names(vec![
            "icon-dxh123.png".to_string(),
            "video/demo-dxh456.mp4".to_string(),
            "main-aaa.css".to_string(),
            "tailwind-bbb.css".to_string(),
        ]);
        assert_eq!(
            index.find("icon.png").as_deref(),
            Some("/assets/icon-dxh123.png")
        );
        assert_eq!(
            index.find("video/demo.mp4").as_deref(),
            Some("/assets/video/demo-dxh456.mp4")
        );
        assert_eq!(
            index.find("main.css").as_deref(),
            Some("/assets/main-aaa.css")
        );
        assert_eq!(
            index.find("tailwind.css").as_deref(),
            Some("/assets/tailwind-bbb.css")
        );
        assert_eq!(index.find("missing.png"), None);
    }

    #[test]
    fn prefers_exact_asset_path() {
        let index =
            AssetIndex::from_names(vec!["icon-123.png".to_string(), "icon.png".to_string()]);
        assert_eq!(index.find("icon.png").as_deref(), Some("/assets/icon.png"));
    }

    #[test]
    fn build_page_replaces_markers_and_injects_body() {
        let shell = "<html><head>\n<!-- seo:start -->\n<title>old</title>\n<!-- seo:end -->\n</head><body><div id=\"main\"></div></body></html>";
        let meta = seo::seo_for_path("/plugins");
        let css = "        <link rel=\"stylesheet\" href=\"/assets/main-aaa.css\">\n";
        let html = build_page(shell, &meta, "<h1>Plugin Library</h1>", css).unwrap();

        assert!(!html.contains("<title>old</title>"));
        assert!(html.contains("<title>Plugin Library — Companion</title>"));
        assert!(
            html.contains("rel=\"canonical\" href=\"https://companion-lab.github.io/plugins/\"")
        );
        assert!(html.contains("application/ld+json"));
        assert!(html.contains("/assets/main-aaa.css"));
        assert!(html.contains(
            "<div id=\"main\"><div id=\"prerender\"><h1>Plugin Library</h1></div></div>"
        ));
    }

    #[test]
    fn build_page_errors_on_missing_markers() {
        let meta = seo::seo_for_path("/");
        assert!(build_page(
            "<html><head></head><body><div id=\"main\"></div></body></html>",
            &meta,
            "x",
            ""
        )
        .is_err());
        assert!(build_page(
            "<html><head><!-- seo:start --><!-- seo:end --></head><body></body></html>",
            &meta,
            "x",
            ""
        )
        .is_err());
    }

    #[test]
    fn output_paths_match_routes() {
        let root = Path::new("/tmp/public");
        assert_eq!(
            output_path(root, "/"),
            PathBuf::from("/tmp/public/index.html")
        );
        assert_eq!(
            output_path(root, "/docs/installation"),
            PathBuf::from("/tmp/public/docs/installation/index.html")
        );
        assert_eq!(
            output_path(root, "/plugins/"),
            PathBuf::from("/tmp/public/plugins/index.html")
        );
    }

    /// End-to-end render of every route through dioxus-ssr into a temp dir.
    #[test]
    fn prerenders_all_routes_into_static_files() {
        let dir =
            std::env::temp_dir().join(format!("companion-prerender-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("assets/video")).unwrap();

        let shell = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<!-- seo:start -->
<title>placeholder</title>
<!-- seo:end -->
</head>
<body>
<div id="main"></div>
</body>
</html>"#;
        fs::write(dir.join("shell.html"), shell).unwrap();
        for file in [
            "assets/main-aaa.css",
            "assets/tailwind-bbb.css",
            "assets/icon-ccc.png",
            "assets/video/demo-ddd.mp4",
        ] {
            fs::write(dir.join(file), "x").unwrap();
        }

        let options = Options {
            public_dir: dir.clone(),
            shell: dir.join("shell.html"),
        };
        let summary = prerender(&options).unwrap();
        assert!(summary.iter().any(|line| line.contains("prerendered /")));

        let home = fs::read_to_string(dir.join("index.html")).unwrap();
        assert!(home.contains("<h1"), "home must contain an H1");
        assert!(home.contains("A 3D VRM avatar"));
        assert!(
            home.contains("<title>Companion — a transparent VRM avatar on your desktop</title>")
        );
        assert!(home.contains("<link rel=\"canonical\" href=\"https://companion-lab.github.io/\">"));
        assert!(home.contains("/assets/main-aaa.css"));
        assert!(home.contains("/assets/tailwind-bbb.css"));
        assert!(home.contains("/assets/icon-ccc.png"));
        assert!(home.contains("/assets/video/demo-ddd.mp4"));
        assert!(home.contains("application/ld+json"));
        assert!(!home.contains(env!("CARGO_MANIFEST_DIR")));
        assert!(home.contains("<div id=\"prerender\">"));

        let installation = fs::read_to_string(dir.join("docs/installation/index.html")).unwrap();
        assert!(installation.contains("Installing Companion"));
        assert!(
            installation.contains("<title>Installing Companion · Companion Documentation</title>")
        );
        assert!(installation.contains("https://companion-lab.github.io/docs/installation/"));

        let usage = fs::read_to_string(dir.join("docs/usage/index.html")).unwrap();
        assert!(usage.contains("Using Companion"));
        assert!(usage.contains("<title>Using Companion · Companion Documentation</title>"));

        let importing = fs::read_to_string(dir.join("docs/importing-plugins/index.html")).unwrap();
        assert!(importing.contains("Importing plugins"));
        assert!(importing.contains("https://companion-lab.github.io/docs/importing-plugins/"));

        let plugins = fs::read_to_string(dir.join("plugins/index.html")).unwrap();
        assert!(plugins.contains("<h1"));
        assert!(plugins.contains("library"));
        assert!(plugins.contains("<title>Plugin Library — Companion</title>"));

        let legal = fs::read_to_string(dir.join("legal/index.html")).unwrap();
        assert!(legal.contains("Privacy"));
        assert!(legal.contains("Terms"));
        assert!(legal.contains("<title>Privacy &amp; Terms — Companion</title>"));

        let not_found = fs::read_to_string(dir.join("404.html")).unwrap();
        assert!(not_found.contains("noindex,nofollow"));
        assert!(!not_found.contains("rel=\"canonical\""));
        assert!(not_found.contains("404"));

        let sitemap = fs::read_to_string(dir.join("sitemap.xml")).unwrap();
        assert!(sitemap.contains("<loc>https://companion-lab.github.io/</loc>"));
        assert!(
            sitemap.contains("<loc>https://companion-lab.github.io/docs/importing-plugins/</loc>")
        );
        assert!(sitemap.contains("<loc>https://companion-lab.github.io/plugins/</loc>"));
        assert!(sitemap.contains("<loc>https://companion-lab.github.io/legal/</loc>"));
        assert!(!sitemap.contains("companion-landing-page"));

        let _ = fs::remove_dir_all(&dir);
    }
}
