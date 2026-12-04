//! AniWorld HTML and JSON interpretation. Pure functions make site changes testable.
use std::{
    collections::{BTreeMap, HashSet},
    sync::LazyLock,
};

use anyhow::{Context, Result};
use scraper::{Html, Selector};
use url::Url;

use crate::model::{Episode, Genre, Host, Series};

static SEL_SERIES_TITLE: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("h1.series-hero__title, h1[itemprop='name'], .series-title h1")
        .expect("valid selector")
});
static SEL_SEASONS_LINKS: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("#season-nav a[href], #stream > ul:first-of-type a[href]")
        .expect("valid selector")
});
static SEL_EPISODES_ROWS: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("table.seasonEpisodesList tbody tr[data-episode-id]").expect("valid selector")
});
static SEL_EPISODES_NEW_ROWS: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("table.episode-table tbody tr.episode-row").expect("valid selector")
});
static SEL_EPISODES_LINKS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("td a[href]").expect("valid selector"));
static SEL_EPISODES_TITLES: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("td.seasonEpisodeTitle").expect("valid selector"));
static SEL_EPISODE_TITLE_GER: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".episode-title-ger").expect("valid selector"));
static SEL_EPISODE_TITLE_ENG: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".episode-title-eng").expect("valid selector"));
static SEL_EPISODES_NAV: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("#episode-nav a[href], #stream a[data-episode-id][href]")
        .expect("valid selector")
});
static SEL_HOSTS_NEW_ITEMS: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("button.link-box[data-play-url][data-language-id]").expect("valid selector")
});
static SEL_HOSTS_NEW_LABEL: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".hb-item__text").expect("valid selector"));
static SEL_HOSTS_ITEMS: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("li[data-link-target][data-lang-key]").expect("valid selector")
});
static SEL_HOSTS_LABELS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("h4").expect("valid selector"));
static SEL_CATALOG_ITEMS: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse(
        "a.show-card[href*='/anime/'], ul.series-list li.series-item a[href*='/anime/'], .seriesListContainer a[href*='/anime/stream/']",
    )
    .expect("valid selector")
});
static SEL_CATALOG_TITLE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("h3").expect("valid selector"));
static SEL_CATALOG_IMG: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("img[alt]").expect("valid selector"));
static SEL_GENRE_BLOCKS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.genre").expect("valid selector"));
static SEL_GENRE_NEW_HEADERS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("div.background-1").expect("valid selector"));
static SEL_GENRE_TITLE: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse(".seriesGenreList h3, .genreTitle h3, h3").expect("valid selector")
});
static SEL_GENRE_ANIME_LINKS: LazyLock<Selector> = LazyLock::new(|| {
    Selector::parse("ul li a[href*='/anime/'], li a[href*='/anime/']").expect("valid selector")
});
static SEL_PAGER_LINKS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a.pager-btn[href]").expect("valid selector"));
static SEL_FILM_LINKS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a[href*='/movies/']").expect("valid selector"));
static SEL_FILM_GENRE_LINKS: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a[href*='/genres/']").expect("valid selector"));
static SEL_FILM_NEXT_PAGE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("a.page-link[rel='next'][href]").expect("valid selector"));
static SEL_FILM_CSRF: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("meta[name='csrf-token']").expect("valid selector"));
static SEL_FILM_PROVIDER_ROW: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".provider-row").expect("valid selector"));
static SEL_FILM_PROVIDER_LANG: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".provider-row__lang").expect("valid selector"));
static SEL_FILM_PROVIDER_CHIP: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("[data-provider-chip]").expect("valid selector"));
static SEL_FILM_CHIP_NAME: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse(".provider-chip__name").expect("valid selector"));
static SEL_FILM_TITLE: LazyLock<Selector> =
    LazyLock::new(|| Selector::parse("h1.pt-0, main h1, h1").expect("valid selector"));

fn unescape_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp_idx) = rest.find('&') {
        out.push_str(&rest[..amp_idx]);
        let after_amp = &rest[amp_idx + 1..];
        if let Some(semi_idx) = after_amp.find(';') {
            if semi_idx <= 8 {
                let entity = &after_amp[..semi_idx];
                match entity {
                    "amp" => out.push('&'),
                    "apos" | "#039" | "#39" => out.push('\''),
                    "quot" | "#034" | "#34" => out.push('"'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "ndash" | "#8211" => out.push('–'),
                    "mdash" | "#8212" => out.push('—'),
                    _ => {
                        out.push('&');
                        out.push_str(&after_amp[..=semi_idx]);
                    }
                }
                rest = &after_amp[semi_idx + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after_amp;
    }
    out.push_str(rest);
    out
}

fn stream_clean_text<'a>(iter: impl IntoIterator<Item = &'a str>) -> String {
    let mut out = String::new();
    let mut first = true;
    for chunk in iter {
        for word in chunk.split_whitespace() {
            if !first {
                out.push(' ');
            }
            out.push_str(word);
            first = false;
        }
    }
    if out.contains('&') {
        unescape_entities(&out)
    } else {
        out
    }
}

pub fn plain_text(html: &str) -> String {
    let fragment = Html::parse_fragment(html);
    stream_clean_text(fragment.root_element().text())
}

fn resolved_url(root: &Url, href: &str) -> Option<Url> {
    root.join(href)
        .ok()
        .filter(|u| matches!(u.scheme(), "http" | "https"))
}

fn extract_series_slug(path: &str) -> Option<&str> {
    let relative = path
        .strip_prefix("/anime/stream/")
        .or_else(|| path.strip_prefix("/anime/"))?
        .trim_end_matches('/');
    if relative.is_empty() || relative.contains('/') {
        return None;
    }
    Some(relative)
}

fn extract_onclick_path(onclick: &str) -> Option<&str> {
    let pos = onclick.find("window.location")?;
    let after = &onclick[pos + "window.location".len()..];
    let q_start = after.find(['\'', '"'])?;
    let quote = after.as_bytes()[q_start] as char;
    let rest = &after[q_start + 1..];
    let q_end = rest.find(quote)?;
    Some(&rest[..q_end])
}

pub fn search_results(body: &str, root: &Url) -> Result<Vec<Series>> {
    let data: serde_json::Value =
        serde_json::from_str(body).context("Search endpoint returned non-JSON data")?;
    let items = data
        .get("shows")
        .and_then(|v| v.as_array())
        .or_else(|| data.as_array())
        .or_else(|| data.get("results").and_then(|v| v.as_array()))
        .context("Search response does not contain a show list")?;
    let mut seen = HashSet::with_capacity(items.len());
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let (Some(title), Some(href)) = (
            item.get("name")
                .or_else(|| item.get("title"))
                .and_then(|v| v.as_str()),
            item.get("url")
                .or_else(|| item.get("link"))
                .and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        let Some(url) = resolved_url(root, href) else {
            continue;
        };
        let Some(slug) = extract_series_slug(url.path()) else {
            continue;
        };
        if !seen.insert(slug.to_owned()) {
            continue;
        }
        let title = plain_text(title);
        if title.is_empty() {
            continue;
        }
        result.push(Series {
            title,
            slug: slug.to_owned(),
            url: url.to_string(),
        });
    }
    Ok(result)
}

pub fn series_title(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    doc.select(&SEL_SERIES_TITLE)
        .next()
        .map(|n| stream_clean_text(n.text()))
        .filter(|s| !s.is_empty())
}

pub fn seasons(html: &str) -> Vec<u32> {
    let doc = Html::parse_document(html);
    let mut order = BTreeMap::new();
    for link in doc.select(&SEL_SEASONS_LINKS) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let trimmed = href.trim_end_matches('/');
        if trimmed.ends_with("/filme") {
            order.insert(0, ());
        } else if let Some(n) = trimmed
            .rsplit_once("/staffel-")
            .and_then(|(_, tail)| tail.parse::<u32>().ok())
        {
            order.insert(n, ());
        }
    }
    order.into_keys().collect()
}

fn id_from_path(url: &str) -> Option<(u32, u32)> {
    let path = url.trim_end_matches('/');
    let (_, suffix) = path.rsplit_once('/')?;
    let (season, prefix) = if path.contains("/filme/") {
        (0, "film-")
    } else {
        (1, "episode-")
    };
    let number = suffix.strip_prefix(prefix)?.parse::<u32>().ok()?;
    if number == 0 {
        return None;
    }
    if season == 0 {
        return Some((0, number));
    }
    let (season_raw, _) = path.split_once("/staffel-")?.1.split_once('/')?;
    let s = season_raw.parse::<u32>().ok()?;
    Some((s, number))
}

pub fn episodes(html: &str, base: &Url, selected_season: u32) -> Vec<Episode> {
    let doc = Html::parse_document(html);
    let mut by_number = BTreeMap::<u32, Episode>::new();
    for row in doc.select(&SEL_EPISODES_ROWS) {
        let Some(link) = row.select(&SEL_EPISODES_LINKS).next() else {
            continue;
        };
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Some((season, number)) = id_from_path(href) else {
            continue;
        };
        if season != selected_season {
            continue;
        }
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let title = row
            .select(&SEL_EPISODES_TITLES)
            .next()
            .map(|e| stream_clean_text(e.text()))
            .unwrap_or_default();
        let title = if title.is_empty() {
            format!("Episode {number}")
        } else {
            title
        };
        by_number.insert(
            number,
            Episode {
                season,
                number,
                title,
                url: url.to_string(),
            },
        );
    }
    for row in doc.select(&SEL_EPISODES_NEW_ROWS) {
        let Some(href) = row
            .value()
            .attr("onclick")
            .and_then(extract_onclick_path)
            .or_else(|| {
                row.select(&SEL_EPISODES_LINKS)
                    .next()
                    .and_then(|l| l.value().attr("href"))
            })
        else {
            continue;
        };
        let Some((season, number)) = id_from_path(href) else {
            continue;
        };
        if season != selected_season {
            continue;
        }
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let ger = row
            .select(&SEL_EPISODE_TITLE_GER)
            .next()
            .map(|e| stream_clean_text(e.text()))
            .unwrap_or_default();
        let eng = row
            .select(&SEL_EPISODE_TITLE_ENG)
            .next()
            .map(|e| stream_clean_text(e.text()))
            .unwrap_or_default();
        let title = match (ger.is_empty(), eng.is_empty()) {
            (false, false) if ger != eng => format!("{ger} - {eng}"),
            (false, _) => ger,
            (true, false) => eng,
            (true, true) => format!("Episode {number}"),
        };
        by_number.insert(
            number,
            Episode {
                season,
                number,
                title,
                url: url.to_string(),
            },
        );
    }
    if by_number.is_empty() {
        for link in doc.select(&SEL_EPISODES_NAV) {
            let Some(href) = link.value().attr("href") else {
                continue;
            };
            let Some((season, number)) = id_from_path(href) else {
                continue;
            };
            if season != selected_season {
                continue;
            }
            let Some(url) = resolved_url(base, href) else {
                continue;
            };
            by_number.insert(
                number,
                Episode {
                    season,
                    number,
                    title: format!("Episode {number}"),
                    url: url.to_string(),
                },
            );
        }
    }
    by_number.into_values().collect()
}

fn language_key(key: &str) -> String {
    match key {
        "1" => "ger-dub".to_owned(),
        "2" => "eng-sub".to_owned(),
        "3" => "ger-sub".to_owned(),
        _ => format!("unknown-{key}"),
    }
}

pub fn hosts(html: &str, base: &Url) -> Vec<Host> {
    let doc = Html::parse_document(html);
    let mut found = Vec::new();
    let mut seen = HashSet::new();

    for btn in doc.select(&SEL_HOSTS_NEW_ITEMS) {
        let Some(href) = btn.value().attr("data-play-url") else {
            continue;
        };
        let Some(lang) = btn.value().attr("data-language-id") else {
            continue;
        };
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let name = btn
            .value()
            .attr("data-provider-name")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                btn.select(&SEL_HOSTS_NEW_LABEL)
                    .next()
                    .map(|node| stream_clean_text(node.text()))
                    .unwrap_or_default()
            });
        if name.is_empty() {
            continue;
        }
        if seen.insert((name.clone(), lang.to_owned(), url.to_string())) {
            found.push(Host {
                name,
                language: language_key(lang),
                url: url.to_string(),
            });
        }
    }

    if !found.is_empty() {
        return found;
    }

    for li in doc.select(&SEL_HOSTS_ITEMS) {
        let Some(href) = li.value().attr("data-link-target") else {
            continue;
        };
        let Some(lang) = li.value().attr("data-lang-key") else {
            continue;
        };
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let name = li
            .select(&SEL_HOSTS_LABELS)
            .next()
            .map(|node| stream_clean_text(node.text()))
            .unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        if seen.insert((name.clone(), lang.to_owned(), url.to_string())) {
            found.push(Host {
                name,
                language: language_key(lang),
                url: url.to_string(),
            });
        }
    }
    found
}

pub fn catalog_next_pages(html: &str, base: &Url) -> Vec<Url> {
    let doc = Html::parse_document(html);
    let mut urls = Vec::new();
    let mut seen = HashSet::new();
    for link in doc.select(&SEL_PAGER_LINKS) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        if url.query().is_some_and(|q| q.contains("page=")) && seen.insert(url.to_string()) {
            urls.push(url);
        }
    }
    urls
}

pub fn parse_catalog_page(html: &str, base: &Url) -> Vec<Series> {
    let doc = Html::parse_document(html);
    let mut animes = Vec::new();
    let mut seen = HashSet::new();

    for link in doc.select(&SEL_CATALOG_ITEMS) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let Some(slug) = extract_series_slug(url.path()) else {
            continue;
        };
        if !seen.insert(slug.to_string()) {
            continue;
        }

        let title = link
            .select(&SEL_CATALOG_TITLE)
            .next()
            .map(|h3| stream_clean_text(h3.text()))
            .filter(|t| !t.is_empty())
            .or_else(|| {
                link.select(&SEL_CATALOG_IMG)
                    .next()
                    .and_then(|img| img.value().attr("alt"))
                    .map(|s| stream_clean_text([s]))
                    .filter(|t| !t.is_empty())
            })
            .or_else(|| {
                let txt = stream_clean_text(link.text());
                (!txt.is_empty() && !txt.chars().all(|c| c.is_ascii_digit())).then_some(txt)
            })
            .unwrap_or_else(|| {
                link.value()
                    .attr("title")
                    .map(|t| {
                        t.split(" stream online")
                            .next()
                            .unwrap_or(t)
                            .trim()
                            .to_string()
                    })
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| slug.to_string())
            });

        animes.push(Series {
            title,
            slug: slug.to_string(),
            url: url.to_string(),
        });
    }

    animes
}

fn collect_genre_links<'a>(container: scraper::ElementRef<'a>, base: &Url) -> Vec<Series> {
    let mut animes = Vec::new();
    let mut seen = HashSet::new();
    for a in container.select(&SEL_GENRE_ANIME_LINKS) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let Some(slug) = extract_series_slug(url.path()) else {
            continue;
        };
        if !seen.insert(slug.to_string()) {
            continue;
        }
        let title = stream_clean_text(a.text());
        let title = if title.is_empty() {
            a.value()
                .attr("title")
                .map(|t| t.trim_end_matches(" Stream anschauen").trim().to_string())
                .unwrap_or_else(|| slug.to_string())
        } else {
            title
        };
        animes.push(Series {
            title,
            slug: slug.to_string(),
            url: url.to_string(),
        });
    }
    animes
}

pub fn parse_genres(html: &str, base: &Url) -> Vec<Genre> {
    let doc = Html::parse_document(html);
    let mut genres = Vec::new();

    for header in doc.select(&SEL_GENRE_NEW_HEADERS) {
        let Some(title_elem) = header.select(&SEL_GENRE_TITLE).next() else {
            continue;
        };
        let genre_name = stream_clean_text(title_elem.text());
        if genre_name.is_empty() {
            continue;
        }
        let mut sib = header.next_sibling();
        while let Some(node) = sib {
            if let Some(el) = scraper::ElementRef::wrap(node) {
                if el.value().name() == "ul" && el.value().classes().any(|c| c == "series-list") {
                    let animes = collect_genre_links(el, base);
                    if !animes.is_empty() {
                        genres.push(Genre {
                            name: genre_name,
                            animes,
                        });
                    }
                }
                break;
            }
            sib = node.next_sibling();
        }
    }

    if !genres.is_empty() {
        return genres;
    }

    for block in doc.select(&SEL_GENRE_BLOCKS) {
        let Some(title_elem) = block.select(&SEL_GENRE_TITLE).next() else {
            continue;
        };
        let genre_name = stream_clean_text(title_elem.text());
        if genre_name.is_empty() {
            continue;
        }
        let animes = collect_genre_links(block, base);
        if !animes.is_empty() {
            genres.push(Genre {
                name: genre_name,
                animes,
            });
        }
    }

    genres
}

fn extract_film_slug(path: &str) -> Option<&str> {
    let relative = path.strip_prefix("/movies/")?.trim_end_matches('/');
    if relative.is_empty() || relative.contains('/') {
        return None;
    }
    Some(relative)
}

fn map_film_language(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let is_sub = lower.contains("untertitel") || lower.contains("sub");
    if lower.contains("deutsch") || lower.contains("german") {
        if is_sub {
            "ger-sub".to_string()
        } else {
            "ger-dub".to_string()
        }
    } else if lower.contains("engl") {
        if is_sub {
            "eng-sub".to_string()
        } else {
            "eng-dub".to_string()
        }
    } else {
        raw.trim().to_string()
    }
}

pub fn film_search_results(body: &str, root: &Url) -> Result<Vec<Series>> {
    let data: serde_json::Value =
        serde_json::from_str(body).context("Film search endpoint returned non-JSON data")?;
    let items = data
        .get("movies")
        .and_then(|v| v.as_array())
        .context("Film search response missing 'movies' array")?;
    let mut seen = HashSet::with_capacity(items.len());
    let mut result = Vec::with_capacity(items.len());
    for item in items {
        let (Some(title), Some(href)) = (
            item.get("title").and_then(|v| v.as_str()),
            item.get("url").and_then(|v| v.as_str()),
        ) else {
            continue;
        };
        let Some(url) = resolved_url(root, href) else {
            continue;
        };
        let Some(slug) = extract_film_slug(url.path()) else {
            continue;
        };
        if !seen.insert(slug.to_owned()) {
            continue;
        }
        let title = plain_text(title);
        if title.is_empty() {
            continue;
        }
        result.push(Series {
            title,
            slug: slug.to_owned(),
            url: url.to_string(),
        });
    }
    Ok(result)
}

pub fn parse_film_list(html: &str, base: &Url) -> Vec<Series> {
    let doc = Html::parse_document(html);
    let mut films = Vec::new();
    let mut seen = HashSet::new();
    for link in doc.select(&SEL_FILM_LINKS) {
        let Some(href) = link.value().attr("href") else {
            continue;
        };
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let Some(slug) = extract_film_slug(url.path()) else {
            continue;
        };
        if !seen.insert(slug.to_string()) {
            continue;
        }
        let title = link
            .select(&SEL_CATALOG_IMG)
            .next()
            .and_then(|img| img.value().attr("alt"))
            .map(|s| stream_clean_text([s]))
            .filter(|t| !t.is_empty())
            .or_else(|| {
                let txt = stream_clean_text(link.text());
                (!txt.is_empty()).then_some(txt)
            })
            .unwrap_or_else(|| slug.to_string());
        films.push(Series {
            title,
            slug: slug.to_string(),
            url: url.to_string(),
        });
    }
    films
}

pub fn film_next_page(html: &str, base: &Url) -> Option<Url> {
    let doc = Html::parse_document(html);
    doc.select(&SEL_FILM_NEXT_PAGE)
        .next()
        .and_then(|a| a.value().attr("href"))
        .and_then(|href| resolved_url(base, href))
}

pub fn parse_film_genres(html: &str, base: &Url) -> Vec<(String, String)> {
    let doc = Html::parse_document(html);
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for a in doc.select(&SEL_FILM_GENRE_LINKS) {
        let Some(href) = a.value().attr("href") else {
            continue;
        };
        let Some(url) = resolved_url(base, href) else {
            continue;
        };
        let Some(slug) = url.path().strip_prefix("/genres/") else {
            continue;
        };
        let slug = slug.trim_end_matches('/');
        if slug.is_empty() || slug.contains('/') || !seen.insert(slug.to_string()) {
            continue;
        }
        let name = stream_clean_text(a.text());
        if name.is_empty() {
            continue;
        }
        out.push((name, url.to_string()));
    }
    out
}

pub fn film_title(html: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    doc.select(&SEL_FILM_TITLE)
        .next()
        .map(|h| stream_clean_text(h.text()))
        .filter(|s| !s.is_empty())
}

pub fn film_hosts(html: &str, page_url: &Url) -> Vec<Host> {
    let doc = Html::parse_document(html);
    let csrf = doc
        .select(&SEL_FILM_CSRF)
        .next()
        .and_then(|m| m.value().attr("content"))
        .unwrap_or("")
        .trim()
        .to_string();
    let Ok(mint_base) = page_url.join("/n") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for row in doc.select(&SEL_FILM_PROVIDER_ROW) {
        let raw_lang = row
            .select(&SEL_FILM_PROVIDER_LANG)
            .next()
            .map(|n| stream_clean_text(n.text()))
            .unwrap_or_default();
        let language = if raw_lang.is_empty() {
            "unknown".to_string()
        } else {
            map_film_language(&raw_lang)
        };
        for chip in row.select(&SEL_FILM_PROVIDER_CHIP) {
            let Some(payload) = chip.value().attr("data-p") else {
                continue;
            };
            if payload.is_empty() {
                continue;
            }
            let name = chip
                .select(&SEL_FILM_CHIP_NAME)
                .next()
                .map(|n| stream_clean_text(n.text()))
                .filter(|s| !s.is_empty())
                .or_else(|| {
                    chip.value()
                        .attr("aria-label")
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                })
                .unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let mut url = mint_base.clone();
            url.query_pairs_mut()
                .append_pair("p", payload)
                .append_pair("csrf", &csrf)
                .append_pair("ref", page_url.as_str());
            if seen.insert((name.clone(), language.clone(), payload.to_string())) {
                found.push(Host {
                    name,
                    language: language.clone(),
                    url: url.to_string(),
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    fn base() -> Url {
        Url::parse("https://example.test").unwrap()
    }

    #[test]
    fn parse_catalog_and_genres() {
        let catalog_html = r#"<div class="seriesListContainer row">
            <div><a href="/anime/stream/frieren" title="Frieren stream online"><h3>Frieren</h3><small>Fantasy</small></a></div>
            <div><a href="/anime/stream/fate" title="Fate stream online"><h3>Fate</h3><small>Action</small></a></div>
        </div>"#;
        let animes = parse_catalog_page(catalog_html, &base());
        assert_eq!(animes.len(), 2);
        assert_eq!(animes[0].title, "Frieren");
        assert_eq!(animes[1].slug, "fate");

        let genres_html = r#"<div class="genre">
            <div class="seriesGenreList"><h3>Fantasy</h3></div>
            <ul>
                <li><a href="/anime/stream/frieren">Frieren</a></li>
                <li><a href="/anime/stream/re-zero">Re:Zero</a></li>
            </ul>
        </div>
        <div class="genre">
            <div class="seriesGenreList"><h3>Action</h3></div>
            <ul>
                <li><a href="/anime/stream/bleach">Bleach</a></li>
            </ul>
        </div>"#;
        let genres = parse_genres(genres_html, &base());
        assert_eq!(genres.len(), 2);
        assert_eq!(genres[0].name, "Fantasy");
        assert_eq!(genres[0].animes.len(), 2);
        assert_eq!(genres[1].name, "Action");
        assert_eq!(genres[1].animes[0].title, "Bleach");
    }

    #[test]
    fn only_series_in_search() {
        let body = r#"[{"title":"<em>Naruto</em> &amp; Friends","link":"/anime/stream/naruto"},
        {"title":"Episode 1","link":"/anime/stream/naruto/staffel-1/episode-1"},
        {"title":"Naruto duplicate","link":"/anime/stream/naruto"}]"#;
        let got = search_results(body, &base()).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].title, "Naruto & Friends");
    }

    #[test]
    fn parse_series_seasons_and_episodes() {
        let html = r#"<div id="stream"><ul>
            <li><a href="/anime/stream/demo/filme">Filme</a></li>
            <li><a href="/anime/stream/demo/staffel-2">2</a></li>
            <li><a href="/anime/stream/demo/staffel-1">1</a></li>
        </ul></div><table class="seasonEpisodesList"><tbody><tr data-episode-id="12">
        <td><a href="/anime/stream/demo/staffel-1/episode-2">Folge 2</a></td>
        <td class="seasonEpisodeTitle"><a>First &amp; Last</a></td></tr></tbody></table>"#;
        assert_eq!(seasons(html), vec![0, 1, 2]);
        let eps = episodes(html, &base(), 1);
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].number, 2);
        assert_eq!(eps[0].title, "First & Last");
    }

    #[test]
    fn parse_available_languages() {
        let html = r#"<ul><li data-link-target="/redirect/4" data-lang-key="3"><a><h4>VOE</h4></a></li>
        <li data-link-target="/redirect/9" data-lang-key="1"><a><h4>Vidmoly</h4></a></li></ul>"#;
        let got = hosts(html, &base());
        assert_eq!(got[0].language, "ger-sub");
        assert_eq!(got[1].name, "Vidmoly");
    }

    #[test]
    fn parse_new_site_layout() {
        let suggest = r#"{"counts":{"shows":"1"},"shows":[{"name":"Naruto","url":"/anime/naruto","year":2002},{"name":"Ep","url":"/anime/naruto/staffel-1/episode-1"}]}"#;
        let search = search_results(suggest, &base()).unwrap();
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].slug, "naruto");
        assert_eq!(search[0].title, "Naruto");

        let series_html = r#"
        <h1 class="series-hero__title fw-bold">Naruto</h1>
        <nav id="season-nav"><ul>
            <li><a href="/anime/naruto/staffel-0">Filme</a></li>
            <li><a href="/anime/naruto/staffel-1">1</a></li>
        </ul></nav>
        <table class="episode-table"><tbody>
            <tr class="episode-row" onclick="window.location='/anime/naruto/staffel-1/episode-1'">
                <th>1</th>
                <td><strong class="episode-title-ger">Wer ist Naruto?</strong>
                <span class="episode-title-eng">Enter: Naruto Uzumaki!</span></td>
            </tr>
        </tbody></table>"#;
        assert_eq!(series_title(series_html).as_deref(), Some("Naruto"));
        assert_eq!(seasons(series_html), vec![0, 1]);
        let eps = episodes(series_html, &base(), 1);
        assert_eq!(eps.len(), 1);
        assert_eq!(eps[0].title, "Wer ist Naruto? - Enter: Naruto Uzumaki!");

        let host_html = r#"
        <button class="link-box" data-play-url="/r?t=abc" data-provider-name="VOE" data-language-id="1">
            <span class="hb-item__text">VOE</span>
        </button>"#;
        let h = hosts(host_html, &base());
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].name, "VOE");
        assert_eq!(h[0].language, "ger-dub");
        assert!(h[0].url.ends_with("/r?t=abc"));

        let pop_html = r#"<a href="/anime/overgeared" class="show-card"><picture><img alt="Overgeared"></picture></a>"#;
        let pop = parse_catalog_page(pop_html, &base());
        assert_eq!(pop.len(), 1);
        assert_eq!(pop[0].title, "Overgeared");

        let genres_html = r#"
        <div class="background-1"><h3 class="h5">Action</h3></div>
        <ul class="series-list small"><li class="series-item"><a href="/anime/naruto">Naruto</a></li></ul>"#;
        let g = parse_genres(genres_html, &base());
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].name, "Action");
        assert_eq!(g[0].animes[0].slug, "naruto");
    }

    #[test]
    fn parse_filmo_layout() {
        let search_json =
            r#"{"movies":[{"title":"Matrix","url":"http://example.test/movies/matrix-1"}]}"#;
        let films = film_search_results(search_json, &base()).unwrap();
        assert_eq!(films.len(), 1);
        assert_eq!(films[0].slug, "matrix-1");
        assert_eq!(films[0].title, "Matrix");

        let movie_html = r#"
        <html><head><meta name="csrf-token" content="tok123"></head>
        <body><h1 class="pt-0">Masterplan</h1>
        <div class="provider-row">
            <span class="provider-row__lang">Deutsch</span>
            <div data-provider-chip data-p="abc==" aria-label="VOE"><span class="provider-chip__name">VOE</span></div>
        </div></body></html>"#;
        let page = Url::parse("http://example.test/movies/masterplan").unwrap();
        assert_eq!(film_title(movie_html).as_deref(), Some("Masterplan"));
        let hosts = film_hosts(movie_html, &page);
        assert_eq!(hosts.len(), 1);
        assert_eq!(hosts[0].name, "VOE");
        assert_eq!(hosts[0].language, "ger-dub");
        assert!(hosts[0].url.contains("/n?p=abc%3D%3D&csrf=tok123"));
    }
}
