//! SEO metadata for every route, in one place.
//!
//! The same model feeds three consumers:
//! - the runtime [`crate::components::Seo`] component, which updates the
//!   document title/meta/canonical on SPA navigation,
//! - the build-time prerender (`src/prerender.rs`), which writes per-route
//!   static HTML for GitHub Pages, and
//! - `public/sitemap.xml` / the generated sitemap.
//!
//! Add a route (or a docs article) and its metadata follows automatically
//! from [`prerender_paths`].

// The prerender-only helpers (head tags, route lists, sitemap) are unused in
// the normal web/native builds and the wasm-only runtime helpers are unused
// in the native prerender build; don't warn for them there.
#![cfg_attr(not(feature = "prerender"), allow(dead_code))]

use dioxus::prelude::Routable;

use crate::pages::{DocArticle, DOC_ARTICLES};
use crate::route::Route;

/// Production origin of the site (the account-pages root repo).
pub const SITE_URL: &str = "https://companion-lab.github.io";
/// Production root URL, with the trailing slash.
pub const SITE_URL_ROOT: &str = "https://companion-lab.github.io/";
/// Site name used in titles and structured data.
pub const SITE_NAME: &str = "Companion";
/// Default title of the landing page.
pub const DEFAULT_TITLE: &str = "Companion — a transparent VRM avatar on your desktop";
/// Default description of the landing page.
pub const DEFAULT_DESCRIPTION: &str = "Companion puts a transparent 3D VRM avatar on your desktop — the visual body of your AI agent. Open-source, plugin-based, and built with Tauri v2.";
/// Social preview image (public/icon.png, 512×512).
pub const OG_IMAGE: &str = "https://companion-lab.github.io/icon.png";
pub const OG_IMAGE_WIDTH: &str = "512";
pub const OG_IMAGE_HEIGHT: &str = "512";
pub const OG_IMAGE_ALT: &str = "Companion logo";
pub const ROBOTS_INDEX: &str = "index,follow";
pub const ROBOTS_NOINDEX: &str = "noindex,nofollow";

/// Markers around the head block in `index.html` replaced by the prerender.
pub const SEO_START: &str = "<!-- seo:start -->";
pub const SEO_END: &str = "<!-- seo:end -->";
/// The empty root element the prerender fills with the rendered page body.
pub const MAIN_SLOT: &str = "<div id=\"main\"></div>";

/// Metadata for one route.
#[derive(Clone, PartialEq, Debug)]
pub struct SeoMeta {
    pub title: String,
    pub description: String,
    /// Absolute canonical URL; empty for noindex pages.
    pub canonical: String,
    pub noindex: bool,
    /// JSON-LD structured data for the page, if any.
    pub json_ld: Option<String>,
}

/// Normalize a path: drop query/hash, collapse leading/trailing slashes.
/// `/docs/`, `/docs?x=1` and `/docs` all become `/docs`; empty becomes `/`.
pub fn normalize_path(path: &str) -> String {
    let path = path.split(|c| c == '?' || c == '#').next().unwrap_or("/");
    let trimmed = path.trim().trim_matches('/');
    if trimmed.is_empty() {
        "/".to_string()
    } else {
        format!("/{trimmed}")
    }
}

/// Absolute canonical URL for a route path. GitHub Pages serves a
/// `route/index.html` file at `/route/`, so non-root URLs end in a slash.
pub fn canonical_url(path: &str) -> String {
    let path = normalize_path(path);
    if path == "/" {
        format!("{SITE_URL}/")
    } else {
        format!("{SITE_URL}{path}/")
    }
}

/// SEO metadata for a route path (already web-visible paths, e.g. from
/// `use_route` or the prerender's route list).
pub fn seo_for_path(path: &str) -> SeoMeta {
    let path = normalize_path(path);
    match path.as_str() {
        "/" => home_meta(),
        "/docs" | "/docs/installation" => doc_meta(&DOC_ARTICLES[0], "/docs/installation"),
        "/plugins" => {
            let description = "Browse the official Companion plugin library: chat, voice, alarms, calendar, MCP tools, and 3D avatars. Search by name, capability, or permission and download releases.";
            let canonical = canonical_url("/plugins");
            SeoMeta {
                title: format!("Plugin Library — {SITE_NAME}"),
                description: description.to_string(),
                canonical: canonical.clone(),
                noindex: false,
                json_ld: Some(web_page_json_ld("Plugin Library", description, &canonical)),
            }
        }
        "/legal" => {
            let description = "How Companion handles your data, and the terms that apply to using the Companion app and this website.";
            let canonical = canonical_url("/legal");
            SeoMeta {
                title: format!("Privacy & Terms — {SITE_NAME}"),
                description: description.to_string(),
                canonical: canonical.clone(),
                noindex: false,
                json_ld: Some(web_page_json_ld("Privacy & Terms", description, &canonical)),
            }
        }
        _ => {
            if let Some(slug) = path.strip_prefix("/docs/") {
                if let Some(article) = DOC_ARTICLES.iter().find(|a| a.slug == slug) {
                    return doc_meta(article, &path);
                }
                return SeoMeta {
                    title: "Documentation not found · Companion Documentation".to_string(),
                    description: "The documentation record you were looking for does not exist."
                        .to_string(),
                    canonical: String::new(),
                    noindex: true,
                    json_ld: None,
                };
            }
            not_found_meta()
        }
    }
}

/// SEO metadata for a router route.
pub fn seo_for_route(route: &Route) -> SeoMeta {
    match route {
        Route::Home {} => seo_for_path("/"),
        Route::Docs {} => seo_for_path("/docs"),
        Route::DocsArticle { slug } => seo_for_path(&format!("/docs/{slug}")),
        Route::Plugins {} => seo_for_path("/plugins"),
        Route::Legal {} => seo_for_path("/legal"),
        Route::NotFound { .. } => not_found_meta(),
    }
}

/// Every static path the prerender writes: the router's static routes
/// (`/`, `/docs`, `/plugins`, `/legal`) plus one page per docs article.
pub fn prerender_paths() -> Vec<String> {
    let mut paths: Vec<String> = Route::static_routes()
        .into_iter()
        .map(|route| route.to_string())
        .collect();
    for article in DOC_ARTICLES.iter() {
        let path = format!("/docs/{}", article.slug);
        if !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// Canonical URLs that belong in the sitemap: one entry per unique
/// canonical, skipping noindex pages and aliases (`/docs` canonicalizes to
/// `/docs/installation/`).
pub fn sitemap_paths() -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    for path in prerender_paths() {
        let meta = seo_for_path(&path);
        if !meta.noindex && !meta.canonical.is_empty() && !urls.contains(&meta.canonical) {
            urls.push(meta.canonical);
        }
    }
    urls
}

/// The full `<head>` SEO block for one route, HTML-escaped.
pub fn head_tags(meta: &SeoMeta) -> String {
    let title = escape_html(&meta.title);
    let description = escape_html(&meta.description);
    let robots = if meta.noindex {
        ROBOTS_NOINDEX
    } else {
        ROBOTS_INDEX
    };
    // noindex pages have no canonical; their social URL falls back to the root.
    let social_url = if meta.canonical.is_empty() {
        SITE_URL_ROOT.to_string()
    } else {
        meta.canonical.clone()
    };

    let mut tags = String::new();
    tags.push_str(&format!("<title>{title}</title>\n"));
    tags.push_str(&format!(
        "    <meta name=\"description\" content=\"{description}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta name=\"robots\" content=\"{robots}\">\n"
    ));
    if !meta.noindex && !meta.canonical.is_empty() {
        tags.push_str(&format!(
            "    <link rel=\"canonical\" href=\"{}\">\n",
            escape_html(&meta.canonical)
        ));
    }
    tags.push_str("    <link rel=\"icon\" type=\"image/png\" href=\"/favicon.png\">\n");
    tags.push_str("    <link rel=\"icon\" type=\"image/x-icon\" href=\"/favicon.ico\">\n");
    tags.push_str("    <link rel=\"apple-touch-icon\" href=\"/icon.png\">\n");
    tags.push_str("    <meta property=\"og:type\" content=\"website\">\n");
    tags.push_str("    <meta property=\"og:site_name\" content=\"Companion\">\n");
    tags.push_str("    <meta property=\"og:locale\" content=\"en_US\">\n");
    tags.push_str(&format!(
        "    <meta property=\"og:title\" content=\"{title}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta property=\"og:description\" content=\"{description}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta property=\"og:url\" content=\"{}\">\n",
        escape_html(&social_url)
    ));
    tags.push_str(&format!(
        "    <meta property=\"og:image\" content=\"{OG_IMAGE}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta property=\"og:image:width\" content=\"{OG_IMAGE_WIDTH}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta property=\"og:image:height\" content=\"{OG_IMAGE_HEIGHT}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta property=\"og:image:alt\" content=\"{OG_IMAGE_ALT}\">\n"
    ));
    tags.push_str("    <meta name=\"twitter:card\" content=\"summary\">\n");
    tags.push_str(&format!(
        "    <meta name=\"twitter:title\" content=\"{title}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta name=\"twitter:description\" content=\"{description}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta name=\"twitter:image\" content=\"{OG_IMAGE}\">\n"
    ));
    tags.push_str(&format!(
        "    <meta name=\"twitter:image:alt\" content=\"{OG_IMAGE_ALT}\">\n"
    ));
    tags
}

fn home_meta() -> SeoMeta {
    SeoMeta {
        title: DEFAULT_TITLE.to_string(),
        description: DEFAULT_DESCRIPTION.to_string(),
        canonical: canonical_url("/"),
        noindex: false,
        json_ld: Some(home_json_ld()),
    }
}

fn not_found_meta() -> SeoMeta {
    SeoMeta {
        title: format!("Page not found — {SITE_NAME}"),
        description: "The page you were looking for does not exist on the Companion website."
            .to_string(),
        canonical: String::new(),
        noindex: true,
        json_ld: None,
    }
}

fn doc_meta(article: &DocArticle, canonical_path: &str) -> SeoMeta {
    let canonical = canonical_url(canonical_path);
    let headline = article.headline();
    SeoMeta {
        title: format!("{headline} · Companion Documentation"),
        description: article.description.to_string(),
        json_ld: Some(article_json_ld(headline, article.description, &canonical)),
        canonical,
        noindex: false,
    }
}

fn home_json_ld() -> String {
    let template = r#"{
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "Organization",
      "@id": "__SITE__/#organization",
      "name": "Companion Lab",
      "url": "https://github.com/companion-lab",
      "logo": "__SITE__/icon.png"
    },
    {
      "@type": "WebSite",
      "@id": "__SITE__/#website",
      "url": "__SITE__/",
      "name": "Companion",
      "description": "__DESC__",
      "publisher": { "@id": "__SITE__/#organization" }
    },
    {
      "@type": "SoftwareApplication",
      "@id": "__SITE__/#software",
      "name": "Companion",
      "applicationCategory": "UtilityApplication",
      "operatingSystem": "Windows, macOS, Linux",
      "description": "__DESC__",
      "url": "__SITE__/",
      "image": "__SITE__/icon.png",
      "license": "https://opensource.org/licenses/MIT",
      "isAccessibleForFree": true,
      "offers": { "@type": "Offer", "price": "0", "priceCurrency": "USD" },
      "author": { "@id": "__SITE__/#organization" },
      "publisher": { "@id": "__SITE__/#organization" }
    }
  ]
}"#;
    template
        .replace("__SITE__", SITE_URL)
        .replace("__DESC__", &json_escape(DEFAULT_DESCRIPTION))
}

fn article_json_ld(title: &str, description: &str, url: &str) -> String {
    let template = r#"{
  "@context": "https://schema.org",
  "@graph": [
    {
      "@type": "TechArticle",
      "headline": "__TITLE__",
      "description": "__DESC__",
      "url": "__URL__",
      "mainEntityOfPage": "__URL__",
      "inLanguage": "en",
      "isPartOf": { "@type": "WebSite", "name": "Companion", "url": "__SITE__/" },
      "publisher": {
        "@type": "Organization",
        "name": "Companion Lab",
        "url": "https://github.com/companion-lab"
      }
    },
    {
      "@type": "BreadcrumbList",
      "itemListElement": [
        { "@type": "ListItem", "position": 1, "name": "Home", "item": "__SITE__/" },
        { "@type": "ListItem", "position": 2, "name": "Documentation", "item": "__SITE__/docs/" },
        { "@type": "ListItem", "position": 3, "name": "__TITLE__", "item": "__URL__" }
      ]
    }
  ]
}"#;
    template
        .replace("__SITE__", SITE_URL)
        .replace("__TITLE__", &json_escape(title))
        .replace("__DESC__", &json_escape(description))
        .replace("__URL__", &json_escape(url))
}

fn web_page_json_ld(name: &str, description: &str, url: &str) -> String {
    let template = r#"{
  "@context": "https://schema.org",
  "@type": "WebPage",
  "name": "__NAME__",
  "description": "__DESC__",
  "url": "__URL__",
  "inLanguage": "en",
  "isPartOf": { "@type": "WebSite", "name": "Companion", "url": "__SITE__/" }
}"#;
    template
        .replace("__SITE__", SITE_URL)
        .replace("__NAME__", &json_escape(name))
        .replace("__DESC__", &json_escape(description))
        .replace("__URL__", &json_escape(url))
}

/// Escape text for HTML text/attribute contexts.
pub fn escape_html(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Escape text for a JSON string literal.
pub fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_prerendered_path_has_metadata() {
        let paths = prerender_paths();
        assert!(paths.contains(&"/".to_string()));
        assert!(paths.contains(&"/plugins".to_string()));
        assert!(paths.contains(&"/legal".to_string()));
        for article in DOC_ARTICLES.iter() {
            let path = format!("/docs/{}", article.slug);
            assert!(paths.contains(&path), "missing prerender path {path}");
        }

        for path in &paths {
            let meta = seo_for_path(path);
            assert!(!meta.noindex, "{path} must be indexable");
            assert!(
                meta.canonical.starts_with(SITE_URL),
                "{path} canonical {} must start with {SITE_URL}",
                meta.canonical
            );
            assert!(!meta.title.is_empty());
            assert!(!meta.description.is_empty());
            assert!(meta.json_ld.is_some(), "{path} should have JSON-LD");
            assert!(
                !meta.canonical.contains("companion-landing-page"),
                "{path} must not use the old project-repo prefix"
            );
        }
    }

    #[test]
    fn docs_alias_canonicalizes_to_installation() {
        let docs = seo_for_path("/docs");
        let installation = seo_for_path("/docs/installation/");
        assert_eq!(
            docs.canonical,
            "https://companion-lab.github.io/docs/installation/"
        );
        assert_eq!(docs.canonical, installation.canonical);
        assert_eq!(docs.title, installation.title);
        assert_eq!(docs.title, "Installing Companion · Companion Documentation");
    }

    #[test]
    fn unknown_paths_are_noindex() {
        let unknown = seo_for_path("/does-not-exist");
        assert!(unknown.noindex);
        assert!(unknown.canonical.is_empty());
        assert!(unknown.json_ld.is_none());
        assert_eq!(unknown.title, "Page not found — Companion");

        let unknown_doc = seo_for_path("/docs/nope");
        assert!(unknown_doc.noindex);
        assert_eq!(
            unknown_doc.title,
            "Documentation not found · Companion Documentation"
        );

        let route_not_found = seo_for_route(&Route::NotFound {
            segments: vec!["nope".to_string()],
        });
        assert!(route_not_found.noindex);
    }

    #[test]
    fn canonical_urls_use_trailing_slash() {
        assert_eq!(canonical_url("/"), "https://companion-lab.github.io/");
        assert_eq!(
            canonical_url("/docs/usage/"),
            "https://companion-lab.github.io/docs/usage/"
        );
        assert_eq!(
            canonical_url("plugins?x=1#y"),
            "https://companion-lab.github.io/plugins/"
        );
    }

    #[test]
    fn head_tags_escape_and_respect_noindex() {
        let meta = SeoMeta {
            title: "A \"quoted\" <title> & more".to_string(),
            description: "Tom & Jerry's <plan>".to_string(),
            canonical: "https://companion-lab.github.io/x/".to_string(),
            noindex: true,
            json_ld: None,
        };
        let tags = head_tags(&meta);
        assert!(tags.contains("&quot;quoted&quot;"));
        assert!(tags.contains("&lt;title&gt;"));
        assert!(tags.contains("Tom &amp; Jerry&#39;s &lt;plan&gt;"));
        assert!(tags.contains("noindex,nofollow"));
        assert!(!tags.contains("rel=\"canonical\""));
    }

    #[test]
    fn json_ld_shapes() {
        let home = seo_for_path("/");
        let home_json = home.json_ld.unwrap();
        assert!(home_json.contains("\"SoftwareApplication\""));
        assert!(home_json.contains("\"WebSite\""));
        assert!(home_json.contains(SITE_URL));

        let article = seo_for_path("/docs/usage");
        let article_json = article.json_ld.unwrap();
        assert!(article_json.contains("\"TechArticle\""));
        assert!(article_json.contains("\"BreadcrumbList\""));
        assert!(article_json.contains("https://companion-lab.github.io/docs/usage/"));
        assert_eq!(article.title, "Using Companion · Companion Documentation");
        assert_eq!(article.description, DOC_ARTICLES[1].description);
    }

    #[test]
    fn sitemap_paths_are_unique_canonicals_without_alias() {
        let urls = sitemap_paths();
        assert!(urls.contains(&"https://companion-lab.github.io/".to_string()));
        assert!(urls.contains(&"https://companion-lab.github.io/docs/installation/".to_string()));
        assert!(
            urls.contains(&"https://companion-lab.github.io/docs/importing-plugins/".to_string())
        );
        assert!(urls.contains(&"https://companion-lab.github.io/plugins/".to_string()));
        assert!(urls.contains(&"https://companion-lab.github.io/legal/".to_string()));
        assert!(!urls.contains(&"https://companion-lab.github.io/docs/".to_string()));
        let mut deduped = urls.clone();
        deduped.sort();
        deduped.dedup();
        assert_eq!(deduped.len(), urls.len());
    }

    #[test]
    fn sitemap_routes_cover_docs_articles() {
        let urls = sitemap_paths();
        for article in DOC_ARTICLES.iter() {
            let expected = format!("{SITE_URL}/docs/{}/", article.slug);
            assert!(urls.contains(&expected), "sitemap misses {expected}");
        }
    }
}
