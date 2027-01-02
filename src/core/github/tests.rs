use super::*;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    thread,
};

fn fixture() -> Result<(tempfile::TempDir, Paths)> {
    let tmp = tempfile::tempdir()?;
    let paths = Paths {
        root: tmp.path().join("gdvm"),
        templates: tmp.path().join("templates"),
        cwd: tmp.path().to_owned(),
        settings: Default::default(),
    };
    Ok((tmp, paths))
}

fn release_json(tag: &str, editions: &[&str]) -> Value {
    json!({"tag_name":tag,"assets":editions.iter().map(|edition|json!({
        "name":filename(&format!("{tag}{edition}"),false).unwrap(),"size":123,"browser_download_url":"https://example.invalid"
    })).collect::<Vec<_>>()})
}

// Respond once per expected request. A request beyond the fixture fails locally.
fn server(responses: Vec<(String, u16, Option<u32>, Value)>) -> Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let api = format!("http://{}/releases", listener.local_addr()?);
    thread::spawn(move || {
        for (suffix, status, next, body) in responses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut input = BufReader::new(&stream);
            let mut line = String::new();
            input.read_line(&mut line).unwrap();
            assert!(line.starts_with(&format!("GET /releases{suffix} ")));
            loop {
                line.clear();
                if input.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
            }
            if status == 0 {
                thread::sleep(Duration::from_millis(250));
                return;
            }
            let link=next.map(|n|format!("Link: <https://example.invalid/repositories/1/releases?page={n}&per_page=100>; rel=\"next\", <https://example.invalid?page=5>; rel=\"last\"\r\n")).unwrap_or_default();
            let body = body.to_string();
            write!(stream,"HTTP/1.1 {status} Test\r\n{link}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    Ok(api)
}

fn page(n: u32) -> String {
    format!("?per_page=100&page={n}")
}

#[tokio::test]
async fn full_history_shared_by_channel_and_edition() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let key = source(true).1;
    let mut first = vec![release_json("4.4-dev2", &[""]); 99];
    first.push(release_json("4.5-rc2", &[""]));
    save(&paths.cache().join(key), serde_json::to_vec(&first)?)?;
    let api = server(vec![
        (page(1), 200, Some(2), json!(first)),
        (
            page(2),
            200,
            Some(3),
            json!([
                release_json("4.5-rc10", &["-mono", ""]),
                release_json("4.5-rc2", &[""]),
                release_json("4.5-beta9", &["-mono"]),
                release_json("4.5-rc3", &[]),
                release_json("4.5-stable", &[""])
            ]),
        ),
        (page(3), 200, None, json!([])),
    ])?;
    let rc = catalog(&paths, Channel::Rc, false, &api, key).await?;
    assert_eq!(rc.ids, ["4.5-rc10", "4.5-rc10-mono", "4.5-rc2"]);
    assert!(!rc.incomplete && rc.warning.is_none());
    let beta = catalog(&paths, Channel::Beta, false, &api, key).await?;
    assert_eq!(beta.ids, ["4.5-beta9-mono"]);
    assert!(beta.warning.is_none());
    assert_eq!(cached_pin(&paths, "4.5-rc10-mono"), PinState::Catalog);
    Ok(())
}

#[tokio::test]
async fn partial_results_never_replace_a_complete_catalog() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let key = source(false).1;
    let first = || {
        (
            page(1),
            200,
            Some(2),
            json!([release_json("4.9-stable", &[""])]),
        )
    };
    let failure = || (page(2), 429, None, json!({}));
    let api = server(vec![first(), failure()])?;
    let partial = catalog(&paths, Channel::Stable, false, &api, key).await?;
    assert!(partial.incomplete && partial.warning.unwrap().contains("429"));
    assert_eq!(partial.ids, ["4.9-stable"]);
    assert!(!paths.cache().join(key).exists());
    let api = server(vec![first(), (page(2), 200, Some(2), json!([]))])?;
    let cycle = catalog(&paths, Channel::Stable, true, &api, key).await?;
    assert!(cycle.incomplete && cycle.warning.unwrap().contains("Repeated"));
    let api = server(vec![(
        page(1),
        200,
        None,
        json!([release_json("4.10-stable", &[""])]),
    )])?;
    let single = catalog(&paths, Channel::Stable, false, &api, key).await?;
    assert!(!single.incomplete && single.warning.is_none());
    assert_eq!(single.ids, ["4.10-stable"]);
    let api = server(vec![first(), failure()])?;
    let fallback = catalog(&paths, Channel::Stable, true, &api, key).await?;
    assert_eq!(fallback.ids, single.ids);
    assert!(!fallback.incomplete && fallback.warning.unwrap().contains("page 2"));
    let offline = catalog(&paths, Channel::Stable, true, &api, key).await?;
    assert_eq!(offline.ids, single.ids);
    assert!(offline.warning.is_some());
    let api = server(vec![
        first(),
        (
            page(2),
            200,
            None,
            json!([release_json("4.10-stable", &["-mono", ""])]),
        ),
    ])?;
    let refreshed = catalog(&paths, Channel::Stable, true, &api, key).await?;
    assert_eq!(
        refreshed.ids,
        ["4.10-stable", "4.10-stable-mono", "4.9-stable"]
    );
    assert!(refreshed.warning.is_none());
    Ok(())
}

#[tokio::test]
async fn exact_pin_lookup_requires_the_platform_asset() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let client = client()?;
    for (tag, edition, expected) in [
        ("4.4.1-stable", "", PinState::Official),
        ("4.0-stable", "-mono", PinState::Official),
        ("4.2-rc1", "", PinState::Official),
        ("4.3-beta10", "-mono", PinState::Official),
        ("4.6-dev3", "-mono", PinState::Official),
        ("4.6-dev4", "-mono", PinState::Unavailable),
        ("4.3-stable", "-mono", PinState::Unavailable),
        ("4.2-stable", "", PinState::Unavailable),
    ] {
        let id = format!("{tag}{edition}");
        assert_eq!(cached_pin(&paths, &id), PinState::Unknown);
        let mut release = release_json(
            tag,
            &[if expected == PinState::Unavailable {
                ""
            } else {
                edition
            }],
        );
        if tag == "4.2-stable" {
            release["assets"][0]["name"] = json!("another-platform.zip");
        }
        let api = server(vec![(format!("/tags/{tag}"), 200, None, release)])?;
        assert_eq!(lookup_at(&paths, &id, &api, &client).await?, expected);
        assert_eq!(cached_pin(&paths, &id), expected);
    }
    assert_eq!(cached_pin(&paths, "studio-stable"), PinState::Custom);
    Ok(())
}

#[tokio::test]
async fn lookup_distinguishes_network_errors_from_missing_tags() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let id = "9.99-stable";
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(100))
        .build()?;
    for code in [404, 403, 429, 0] {
        let api = server(vec![(format!("/tags/{id}"), code, None, json!({}))])?;
        let result = lookup_at(&paths, id, &api, &client).await;
        if code == 404 {
            assert_eq!(result?, PinState::NotFound);
        } else {
            let err = result.unwrap_err();
            let http = err.downcast_ref::<reqwest::Error>().unwrap();
            if code == 0 {
                assert!(http.is_timeout());
            } else {
                assert_eq!(http.status().unwrap().as_u16(), code);
            }
        }
        assert_eq!(cached_pin(&paths, id), PinState::Unknown);
    }
    Ok(())
}

#[tokio::test]
async fn release_notes_survive_cache_and_use_official_pages_only() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let tag = "4.6-rc2";
    let mut row = release_json(tag, &["", "-mono"]);
    row["name"] = json!("Test release");
    row["body"] = json!("First line\r\nSecond line\u{1b}[32m");
    row["published_at"] = json!("2026-12-11T10:00:00Z");
    row["html_url"] = json!("file:///untrusted");
    let api = server(vec![(page(1), 200, None, json!([row]))])?;
    catalog(&paths, Channel::Rc, true, &api, source(true).1).await?;
    let cached = cached_catalog(&paths, Channel::Rc).unwrap();
    let notes = cached.notes("4.6-rc2-mono");
    let text = notes.text(tag);
    assert!(text.contains("Test release · 2026-12-11"));
    assert!(text.contains("First line\nSecond line"));
    assert!(!text.contains('\u{1b}'));
    assert_eq!(
        notes.page(tag).as_deref(),
        Some("https://github.com/godotengine/godot-builds/releases/tag/4.6-rc2")
    );
    Ok(())
}

#[test]
fn development_catalog_requires_matching_assets_and_orders_numerically() -> Result<()> {
    let (_tmp, paths) = fixture()?;
    let rows = [
        release_json("4.7-dev2", &["", "-mono"]),
        release_json("4.7-dev10", &["-mono"]),
        release_json("4.7-dev11", &[]),
        release_json("4.7-beta1", &[""]),
    ];
    save(
        &paths.cache().join(source(true).1),
        serde_json::to_vec(&rows)?,
    )?;
    let dev = cached_catalog(&paths, Channel::Dev).unwrap();
    assert_eq!(dev.ids, ["4.7-dev10-mono", "4.7-dev2", "4.7-dev2-mono"]);
    assert_eq!(cached_pin(&paths, "4.7-dev10-mono"), PinState::Catalog);
    assert_eq!(cached_pin(&paths, "4.7-dev10"), PinState::Unavailable);
    assert_eq!(Channel::for_id("4.7-dev10-mono"), Some(Channel::Dev));
    Ok(())
}
