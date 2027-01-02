use super::*;
use reqwest::{
    Response, StatusCode,
    header::{CONTENT_RANGE, ETAG, IF_RANGE, RANGE},
};
use std::{
    sync::atomic::{AtomicU32, Ordering},
    time::Duration,
};
use tempfile::NamedTempFile;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::time::Instant;

// The queue owns the temporary file only for the lifetime of this session.
pub struct Partial {
    file: NamedTempFile,
    expected: String,
    etag: String,
    bytes: u64,
    total: u64,
}

fn validator(response: &Response) -> Option<&str> {
    let tag = response.headers().get(ETAG)?.to_str().ok()?;
    let opaque = tag.strip_prefix('"')?.strip_suffix('"')?;
    opaque
        .bytes()
        .all(|b| b == b'!' || (b'#'..=b'~').contains(&b))
        .then_some(tag)
}

impl Partial {
    fn matches(&self, response: &Response) -> bool {
        response.status() == StatusCode::PARTIAL_CONTENT
            && validator(response) == Some(&self.etag)
            && response
                .content_length()
                .is_none_or(|len| len == self.total - self.bytes)
            && response.headers().get(CONTENT_RANGE).is_some_and(|range| {
                range == &format!("bytes {}-{}/{}", self.bytes, self.total - 1, self.total)
            })
    }
}

// Pace the response body in slices of at most 100 ms. Cap idle credit
// so a slow response cannot be followed by a large catch-up burst.
async fn pace(available: usize, limit: &AtomicU32, deadline: &mut Instant) -> usize {
    let rate = u64::from(limit.load(Ordering::Relaxed)) * 1024;
    if rate == 0 {
        *deadline = Instant::now();
        return available;
    }
    let bytes = (available as u64).min(rate / 10);
    let now = Instant::now();
    *deadline = (*deadline).max(now - Duration::from_millis(100))
        + Duration::from_secs_f64(bytes as f64 / rate as f64);
    if *deadline > now {
        tokio::time::sleep_until(*deadline).await;
    }
    bytes as usize
}

pub(super) async fn fetch(
    asset: &github::Asset,
    dest: &Path,
    expected: &str,
    tx: &Sender<Progress>,
    cancel: &Cancel,
    retry: &mut Option<Partial>,
    limit: &AtomicU32,
) -> Result<()> {
    let dir = dest.parent().context("Missing downloads directory")?;
    let client = github::client()?;
    let request = || client.get(&asset.browser_download_url);
    let _ = tx.try_send(Progress::Stage("Connecting"));
    let mut response = None;
    let mut bytes = 0;
    let mut total = asset.size;
    if let Some(saved) = retry.as_ref()
        && saved.expected == expected
        && total.is_none_or(|n| n == saved.total)
        && saved.file.path().parent() == Some(dir)
        && saved
            .file
            .path()
            .metadata()
            .is_ok_and(|m| m.len() == saved.bytes)
    {
        let ranged = request()
            .header(RANGE, format!("bytes={}-", saved.bytes))
            .header(IF_RANGE, &saved.etag);
        let resp = cancel.network(ranged.send()).await?;
        if saved.matches(&resp) {
            bytes = saved.bytes;
            total = Some(saved.total);
            response = Some(resp);
        } else if resp.status() == StatusCode::OK && !resp.headers().contains_key(CONTENT_RANGE) {
            // Server ignored Range or the validator changed. Reuse the full response.
            response = Some(resp);
        }
    }
    let tmp = if bytes == 0 {
        *retry = None;
        require_space(dir, total)?;
        NamedTempFile::new_in(dir)?
    } else {
        retry.take().unwrap().file
    };
    let mut resp = match response {
        Some(resp) => resp,
        None => cancel.network(request().send()).await?.error_for_status()?,
    };
    if bytes == 0 {
        ensure!(
            resp.status() == StatusCode::OK && !resp.headers().contains_key(CONTENT_RANGE),
            "Expected a complete archive"
        );
        total = resp.content_length().or(total);
    }
    require_space(dir, total.map(|n| n - bytes))?;
    let etag = validator(&resp).map(str::to_owned);
    let _ = tx.try_send(Progress::Bytes(bytes, total));
    let mut out =
        tokio::io::BufWriter::with_capacity(256 * 1024, tokio::fs::File::from_std(tmp.reopen()?));
    let mut digest = if bytes == 0 {
        Some(Sha512::new())
    } else {
        out.seek(std::io::SeekFrom::Start(bytes)).await?;
        None
    };
    // Flush outstanding writes before retaining or removing the temporary file.
    let transfer: Result<()> = async {
        let mut deadline = Instant::now();
        while let Some(chunk) = cancel.network(resp.chunk()).await? {
            let mut remaining = chunk.as_ref();
            while !remaining.is_empty() {
                cancel.check()?;
                let take = pace(remaining.len(), limit, &mut deadline).await;
                cancel.check()?;
                let (part, rest) = remaining.split_at(take);
                remaining = rest;
                if let Some(digest) = &mut digest {
                    digest.update(part);
                }
                out.write_all(part).await?;
                bytes += part.len() as u64;
                if tx.capacity() > 6 {
                    let _ = tx.try_send(Progress::Bytes(bytes, total));
                }
            }
        }
        ensure!(total.is_none_or(|n| n == bytes), "Incomplete archive");
        Ok(())
    }
    .await;
    out.flush().await?;
    drop(out);
    cancel.check()?;
    if let Err(error) = transfer {
        if let (Some(etag), Some(total)) = (etag, total)
            && bytes > 0
            && bytes < total
            && tmp.as_file().metadata()?.len() == bytes
        {
            *retry = Some(Partial {
                file: tmp,
                expected: expected.into(),
                etag,
                bytes,
                total,
            });
            return Err(error.context("Retry will check whether this download can resume"));
        }
        return Err(error);
    }
    let _ = tx.try_send(Progress::Bytes(bytes, total));
    let _ = tx.try_send(Progress::Stage("Checking archive SHA-512"));
    let actual = if let Some(digest) = digest {
        hex::encode(digest.finalize())
    } else {
        let path = tmp.path().to_owned();
        let token = cancel.clone();
        let sender = tx.clone();
        spawn_blocking(move || token.digest(&path, &sender)).await??
    };
    ensure!(actual == expected, "Archive SHA-512 mismatch");
    cancel.check()?;
    tmp.persist(dest)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };
    const FULL: &str = "200 OK\r\nContent-Length: 6\r\nETag: \"v1\"\r\n\r\nabcdef";
    const CUT: &str = "200 OK\r\nContent-Length: 6\r\nETag: \"v1\"\r\n\r\nabc";
    const REST: &str = "206 Partial Content\r\nContent-Length: 3\r\nETag: \"v1\"\r\nContent-Range: bytes 3-5/6\r\n\r\ndef";

    fn server(responses: Vec<String>) -> Result<(github::Asset, thread::JoinHandle<Vec<String>>)> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let asset = github::Asset {
            size: Some(6),
            name: "test".into(),
            browser_download_url: format!("http://{}/asset", listener.local_addr()?),
        };
        let handle = thread::spawn(move || {
            responses
                .into_iter()
                .map(|response| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let headers = BufReader::new(&stream)
                        .lines()
                        .map_while(Result::ok)
                        .take_while(|line| !line.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    write!(stream, "HTTP/1.1 {response}").unwrap();
                    headers.to_ascii_lowercase()
                })
                .collect()
        });
        Ok((asset, handle))
    }

    #[tokio::test]
    async fn validated_retry_and_restart() -> Result<()> {
        for (response, restart, corrupt) in [
            (REST.into(), false, false),
            (FULL.into(), false, false),
            (REST.replace("v1", "v2"), true, false),
            (REST.replace("3-5/6", "2-4/6"), true, false),
            (REST.replace("3-5/6", "3-5/7"), true, false),
            (
                "416 Range Not Satisfiable\r\nContent-Length: 0\r\n\r\n".into(),
                true,
                false,
            ),
            (REST.replace("def", "xyz"), false, true),
        ] {
            let should_resume = !restart && response != FULL;
            let mut responses = vec![CUT.into(), response];
            if restart {
                responses.push(FULL.into());
            }
            let (asset, handle) = server(responses)?;
            let dir = tempfile::tempdir()?;
            let dest = dir.path().join("archive.zip");
            let (tx, mut rx) = tokio::sync::mpsc::channel(64);
            let mut retry = None;
            let token = Cancel::default();
            let sum = hex::encode(Sha512::digest(b"abcdef"));
            assert!(
                fetch(
                    &asset,
                    &dest,
                    &sum,
                    &tx,
                    &token,
                    &mut retry,
                    &AtomicU32::new(0)
                )
                .await
                .is_err()
            );
            assert_eq!(retry.as_ref().unwrap().bytes, 3);
            assert!(!dest.exists());
            while rx.try_recv().is_ok() {}
            let result = fetch(
                &asset,
                &dest,
                &sum,
                &tx,
                &token,
                &mut retry,
                &AtomicU32::new(0),
            )
            .await;
            let requests = handle.join().unwrap();
            assert!(requests[1].contains("range: bytes=3-"));
            assert!(requests[1].contains("if-range: \"v1\""));
            if restart {
                assert!(!requests[2].contains("range:"));
            }
            let mut resumed = false;
            while let Ok(p) = rx.try_recv() {
                resumed |= matches!(p, Progress::Bytes(3, Some(6)));
            }
            assert_eq!(resumed, should_resume);
            assert!(retry.is_none());
            if corrupt {
                assert!(result.unwrap_err().to_string().contains("SHA-512"));
                assert!(dir.path().read_dir()?.next().is_none());
            } else {
                result?;
                assert_eq!(fs::read(&dest)?, b"abcdef");
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn weak_validator_and_session_end_leave_no_file() -> Result<()> {
        for weak in [true, false] {
            let response = if weak {
                CUT.replace("\"v1\"", "W/\"v1\"")
            } else {
                CUT.into()
            };
            let (asset, handle) = server(vec![response])?;
            let dir = tempfile::tempdir()?;
            let (tx, _) = tokio::sync::mpsc::channel(1);
            let mut retry = None;
            assert!(
                fetch(
                    &asset,
                    &dir.path().join("test"),
                    "",
                    &tx,
                    &Cancel::default(),
                    &mut retry,
                    &AtomicU32::new(0)
                )
                .await
                .is_err()
            );
            handle.join().unwrap();
            assert_eq!(retry.is_some(), !weak);
            drop(retry);
            assert!(dir.path().read_dir()?.next().is_none());
        }
        Ok(())
    }

    #[tokio::test]
    async fn limited_download_can_change_speed_or_cancel_during_wait() -> Result<()> {
        let data = "a".repeat(4096);
        let sum = hex::encode(Sha512::digest(data.as_bytes()));
        for action in ["cancel", "unlimit", "limited"] {
            let (mut asset, handle) = server(vec![format!(
                "200 OK\r\nContent-Length: 4096\r\nETag: \"v1\"\r\n\r\n{data}"
            )])?;
            asset.size = Some(4096);
            let dir = tempfile::tempdir()?;
            let dest = dir.path().join("test");
            let (tx, mut rx) = tokio::sync::mpsc::channel(64);
            let token = Cancel::default();
            let limit = AtomicU32::new(if action == "limited" { 8 } else { 1 });
            let mut retry = None;
            let start = Instant::now();
            let (result, _) = tokio::time::timeout(Duration::from_secs(3), async {
                tokio::join!(
                    fetch(&asset, &dest, &sum, &tx, &token, &mut retry, &limit),
                    async {
                        while let Some(p) = rx.recv().await {
                            if matches!(p,Progress::Bytes(n,_) if n>0) {
                                if action == "cancel" {
                                    token.stop()
                                }
                                if action == "unlimit" {
                                    limit.store(0, Ordering::Relaxed)
                                }
                                break;
                            }
                        }
                    }
                )
            })
            .await?;
            handle.join().unwrap();
            assert!(retry.is_none());
            if action == "cancel" {
                assert!(result.unwrap_err().to_string().contains("Cancelled"));
                assert!(dir.path().read_dir()?.next().is_none());
            } else {
                result?;
                assert_eq!(fs::read_to_string(dest)?, data);
                if action == "limited" {
                    assert!(start.elapsed() >= Duration::from_millis(490));
                }
            }
        }
        Ok(())
    }
}
