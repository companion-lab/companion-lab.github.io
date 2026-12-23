use dioxus::prelude::*;

use crate::{route::Route, seo::seo_for_route};

#[cfg(target_arch = "wasm32")]
use crate::seo::{SeoMeta, ROBOTS_INDEX, ROBOTS_NOINDEX, SITE_URL_ROOT};

/// Keeps the document head in sync with the active route.
///
/// The build-time prerender writes the correct static tags into each page's
/// HTML; this component updates them on client-side navigation (the router's
/// pages never reload, so the prerendered tags of the entry page would
/// otherwise stay). `document::Meta` / `document::Link` are insert-only and
/// never removed, so the tags are upserted in place with `web_sys` instead.
#[component]
pub fn Seo() -> Element {
    let route = use_route::<Route>();
    let meta = seo_for_route(&route);

    #[cfg(target_arch = "wasm32")]
    {
        let meta_for_effect = meta.clone();
        use_effect(use_reactive((&meta_for_effect,), |(meta,)| {
            apply_head_meta(&meta);
        }));
    }

    rsx! {
        document::Title { "{meta.title}" }
    }
}

/// Update the existing head tags in place (creating them only if missing).
#[cfg(target_arch = "wasm32")]
fn apply_head_meta(meta: &SeoMeta) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    let Some(head) = document.head() else {
        return;
    };

    upsert_meta(&document, &head, "name", "description", &meta.description);
    upsert_meta(
        &document,
        &head,
        "name",
        "robots",
        if meta.noindex {
            ROBOTS_NOINDEX
        } else {
            ROBOTS_INDEX
        },
    );
    upsert_meta(&document, &head, "property", "og:title", &meta.title);
    upsert_meta(
        &document,
        &head,
        "property",
        "og:description",
        &meta.description,
    );
    upsert_meta(
        &document,
        &head,
        "property",
        "og:url",
        if meta.canonical.is_empty() {
            SITE_URL_ROOT
        } else {
            &meta.canonical
        },
    );
    upsert_meta(&document, &head, "name", "twitter:title", &meta.title);
    upsert_meta(
        &document,
        &head,
        "name",
        "twitter:description",
        &meta.description,
    );

    if meta.noindex || meta.canonical.is_empty() {
        if let Ok(Some(link)) = document.query_selector("link[rel=\"canonical\"]") {
            link.remove();
        }
    } else {
        upsert_link(&document, &head, "canonical", &meta.canonical);
    }
}

#[cfg(target_arch = "wasm32")]
fn upsert_meta(
    document: &web_sys::Document,
    head: &web_sys::HtmlHeadElement,
    attribute: &str,
    key: &str,
    content: &str,
) {
    let selector = format!("meta[{attribute}=\"{key}\"]");
    let element = match document.query_selector(&selector) {
        Ok(Some(element)) => element,
        _ => {
            let Ok(element) = document.create_element("meta") else {
                return;
            };
            let _ = element.set_attribute(attribute, key);
            let _ = head.append_child(&element);
            element
        }
    };
    let _ = element.set_attribute("content", content);
}

#[cfg(target_arch = "wasm32")]
fn upsert_link(
    document: &web_sys::Document,
    head: &web_sys::HtmlHeadElement,
    rel: &str,
    href: &str,
) {
    let selector = format!("link[rel=\"{rel}\"]");
    let element = match document.query_selector(&selector) {
        Ok(Some(element)) => element,
        _ => {
            let Ok(element) = document.create_element("link") else {
                return;
            };
            let _ = element.set_attribute("rel", rel);
            let _ = head.append_child(&element);
            element
        }
    };
    let _ = element.set_attribute("href", href);
}
