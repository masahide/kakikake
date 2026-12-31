//! The GCS JSON API. No implicit emulator, bucket creation, redirects or retries.
//! A failed write may already have committed. The caller reconciles it by reading.
use std::fmt::Write;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

use serde::Deserialize;
use ureq::http::{Request, Response, header, request};
use ureq::{Agent, AsSendBody, Body};

use super::{Fault, Head};

mod auth;
#[cfg(test)]
mod tests;

const HEAD: &str = "head";
const HEAD_LIMIT: usize = 32 * 1024 * 1024;
const BODY_LIMIT: usize = 24 * 1024 * 1024;
const METADATA_LIMIT: usize = 64 * 1024;
const SERVICE: &str = "https://storage.googleapis.com";

struct Target<'a> {
    bucket: &'a str,
    prefix: &'a str,
    emulator: Option<SocketAddrV4>,
}

fn target<'a>(remote: &'a str, emulator: Option<&str>) -> Result<Target<'a>, Fault> {
    let (bucket, prefix) = remote
        .strip_prefix("gs://")
        .and_then(|s| s.split_once('/'))
        .ok_or(Fault::Invalid)?;
    if !(3..=222).contains(&bucket.len())
        || !bucket.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !bucket.ends_with(|c: char| c.is_ascii_alphanumeric())
        || bucket
            .split('.')
            .any(|part| !(1..=63).contains(&part.len()))
        || !bucket
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b))
        || bucket.parse::<Ipv4Addr>().is_ok()
        || bucket.starts_with("goog")
        || bucket.contains("google")
        || bucket.contains("g00gle")
    {
        return Err(Fault::Invalid);
    }
    // Require a dedicated prefix, with one spelling per object name. Never
    // decode arbitrary input as a URL, accept dot segments or target the root.
    if prefix.len() + 1 + 35 > 1024
        || prefix.split('/').any(|segment| {
            matches!(segment, "" | "." | "..")
                || !segment
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_.~".contains(c))
        })
    {
        return Err(Fault::Invalid);
    }
    let emulator = emulator
        .map(|value| {
            let addr = value.parse::<SocketAddrV4>().map_err(|_| Fault::Invalid)?;
            if *addr.ip() != Ipv4Addr::LOCALHOST || addr.port() == 0 || addr.to_string() != value {
                return Err(Fault::Invalid);
            }
            Ok(addr)
        })
        .transpose()?;
    Ok(Target {
        bucket,
        prefix,
        emulator,
    })
}

pub fn validate(remote: &str, emulator: Option<&str>) -> Result<(), Fault> {
    target(remote, emulator).map(|_| ())
}

// Object names are a single URI component, including the prefix and slashes.
fn encode(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            write!(out, "%{byte:02X}").expect("writing to String");
        }
    }
    out
}

fn limit(name: &str) -> Result<usize, Fault> {
    if name == HEAD {
        return Ok(HEAD_LIMIT);
    }
    let (shard, id) = name.split_once('/').ok_or(Fault::Invalid)?;
    if shard.len() == 2
        && id.len() == 32
        && shard
            .bytes()
            .chain(id.bytes())
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        Ok(BODY_LIMIT)
    } else {
        Err(Fault::Invalid)
    }
}

fn generation(value: &str) -> Result<&str, Fault> {
    if !value.starts_with('0')
        && value.bytes().all(|b| b.is_ascii_digit())
        && value.parse::<i64>().is_ok()
    {
        Ok(value)
    } else {
        Err(Fault::Invalid)
    }
}

pub struct Gcs {
    agent: Agent,
    auth: Option<auth::Credentials>,
    objects: String,
    upload: String,
    bucket: String,
    prefix: String,
}

impl Gcs {
    pub fn open(remote: &str, emulator: Option<&str>) -> Result<Self, Fault> {
        let Target {
            bucket,
            prefix,
            emulator,
        } = target(remote, emulator)?;
        let (host, auth) = match emulator {
            Some(addr) => (format!("http://{addr}"), None),
            None => (SERVICE.to_owned(), Some(auth::Credentials::default())),
        };
        let agent = Agent::config_builder()
            .https_only(auth.is_some())
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        let path = format!("/storage/v1/b/{bucket}/o");
        Ok(Self {
            agent,
            auth,
            objects: format!("{host}{path}"),
            upload: format!("{host}/upload{path}"),
            bucket: bucket.to_owned(),
            prefix: format!("{prefix}/"),
        })
    }

    pub fn head(&mut self) -> Result<Option<Head>, Fault> {
        self.latest(HEAD)
    }

    pub fn latest(&mut self, name: &str) -> Result<Option<Head>, Fault> {
        match self.download(name, None) {
            Ok(head) => Ok(Some(head)),
            Err(Fault::Missing) => {
                self.check_missing(name, false)?;
                Ok(None)
            }
            Err(e) => Err(e),
        }
    }

    pub fn read(&mut self, name: &str, revision: &str) -> Result<Vec<u8>, Fault> {
        match self.download(name, Some(generation(revision)?)) {
            Err(Fault::Missing) => {
                self.check_missing(name, true)?;
                Err(Fault::Missing)
            }
            response => response.map(|object| object.data),
        }
    }

    fn download(&mut self, name: &str, expected: Option<&str>) -> Result<Head, Fault> {
        let max = limit(name)?;
        let object = encode(&format!("{}{name}", self.prefix));
        let mut url = format!("{}/{object}?alt=media", self.objects);
        if let Some(g) = expected {
            write!(url, "&generation={g}&ifGenerationMatch={g}").expect("writing to String");
        }
        let response = self.request(Request::get(url), ())?;
        let mut values = response.headers().get_all("x-goog-generation").iter();
        let value = values
            .next()
            .and_then(|v| v.to_str().ok())
            .ok_or(Fault::Corrupt)?;
        let revision = generation(value).map_err(|_| Fault::Corrupt)?.to_owned();
        if values.next().is_some() {
            return Err(Fault::Corrupt);
        }
        if expected.is_some_and(|g| g != revision) {
            return Err(Fault::Stale);
        }
        let data = bounded(response, max)?;
        if name == HEAD && data.is_empty() {
            return Err(Fault::Corrupt);
        }
        Ok(Head { revision, data })
    }

    pub fn put(
        &mut self,
        name: &str,
        expected: Option<&str>,
        bytes: &[u8],
    ) -> Result<String, Fault> {
        // A body may only replace an existing reservation. A delayed request
        // must never recreate an object that a purge has already removed.
        if bytes.len() > limit(name)? || bytes.is_empty() != (name != HEAD && expected.is_none()) {
            return Err(Fault::Invalid);
        }
        let g = expected.map(generation).transpose()?.unwrap_or("0");
        let full_name = format!("{}{name}", self.prefix);
        let url = format!(
            "{}?uploadType=media&name={}&ifGenerationMatch={g}&fields=bucket,name,size,generation",
            self.upload,
            encode(&full_name)
        );
        let request = Request::post(url).header(header::CONTENT_TYPE, "application/octet-stream");
        let response = self.request(request, bytes).map_err(bucket_error)?;
        #[derive(Deserialize)]
        struct Inserted {
            bucket: String,
            name: String,
            size: String,
            generation: String,
        }
        let inserted: Inserted = metadata(response)?;
        if inserted.bucket != self.bucket
            || inserted.name != full_name
            || inserted.size != bytes.len().to_string()
            || inserted.generation == g
            || generation(&inserted.generation).is_err()
        {
            return Err(Fault::Corrupt);
        }
        Ok(inserted.generation)
    }

    pub fn delete(&mut self, name: &str, expected: &str) -> Result<(), Fault> {
        limit(name)?;
        if name == HEAD {
            return Err(Fault::Invalid);
        }
        let g = generation(expected)?;
        let object = encode(&format!("{}{name}", self.prefix));
        let url = format!(
            "{}/{object}?generation={g}&ifGenerationMatch={g}",
            self.objects
        );
        match self.request(Request::delete(url), ()) {
            Err(Fault::Missing) => {
                self.check_missing(name, true)?;
                Err(Fault::Missing)
            }
            response => response.map(|_| ()),
        }
    }

    // A 404 on an object could mean the whole bucket is gone. Only an
    // authoritative empty listing, including noncurrent generations, permits
    // initializing a new head. Never scan another vault's prefix.
    fn check_missing(&mut self, name: &str, versioned: bool) -> Result<(), Fault> {
        let initializing = name == HEAD && !versioned;
        let full_name = format!("{}{name}", self.prefix);
        let prefix = if initializing {
            &self.prefix
        } else {
            &full_name
        };
        let url = format!(
            "{}?prefix={}&maxResults=1&versions={initializing}&fields=kind,items(name),nextPageToken",
            self.objects,
            encode(prefix)
        );
        let response = self.request(Request::get(url), ()).map_err(bucket_error)?;
        #[derive(Deserialize)]
        struct Item {
            name: String,
        }
        #[derive(Deserialize)]
        struct Listing {
            kind: String,
            #[serde(default)]
            items: Vec<Item>,
            #[serde(rename = "nextPageToken")]
            next_page_token: Option<String>,
        }
        let page: Listing = metadata(response)?;
        if page.kind != "storage#objects" {
            return Err(Fault::Corrupt);
        }
        if !versioned {
            if page.items.iter().any(|item| item.name == full_name) {
                return Err(Fault::Stale);
            }
            if !page.items.is_empty() || page.next_page_token.is_some() {
                return Err(Fault::Corrupt);
            }
        }
        Ok(())
    }

    fn request(
        &mut self,
        mut req: request::Builder,
        data: impl AsSendBody,
    ) -> Result<Response<Body>, Fault> {
        if let Some(auth) = &mut self.auth {
            req = req.header(header::AUTHORIZATION, auth.header()?);
        }
        let req = req
            .header(header::CACHE_CONTROL, "no-cache, no-store")
            .header(header::ACCEPT_ENCODING, "identity")
            .body(data)
            .map_err(|_| Fault::Invalid)?;
        let delete = req.method() == "DELETE";
        let upload = req.method() == "POST";
        let response = self.agent.run(req).map_err(|_| Fault::Unavailable)?;
        match response.status().as_u16() {
            200 => Ok(response),
            201 if upload => Ok(response),
            204 if delete => Ok(response),
            201..=299 => Err(Fault::Corrupt),
            400 | 422 => Err(Fault::Invalid),
            401 | 403 | 407 => {
                self.auth.iter_mut().for_each(auth::Credentials::invalidate);
                if response.status() == 403 && quota_denied(response) {
                    Err(Fault::Quota)
                } else {
                    Err(Fault::Auth)
                }
            }
            404 => Err(Fault::Missing),
            409 | 412 => Err(Fault::Stale),
            413 | 429 | 507 => Err(Fault::Quota),
            _ => Err(Fault::Unavailable),
        }
    }
}

fn bucket_error(e: Fault) -> Fault {
    if e == Fault::Missing {
        Fault::Invalid
    } else {
        e
    }
}

fn bounded(mut response: Response<Body>, max: usize) -> Result<Vec<u8>, Fault> {
    if response
        .body()
        .content_length()
        .is_some_and(|n| n > max as u64)
    {
        return Err(Fault::Corrupt);
    }
    response
        .body_mut()
        .with_config()
        .limit(max as u64)
        .read_to_vec()
        .map_err(|e| match e {
            ureq::Error::BodyExceedsLimit(_) => Fault::Corrupt,
            _ => Fault::Unavailable,
        })
}

fn metadata<T: serde::de::DeserializeOwned>(response: Response<Body>) -> Result<T, Fault> {
    serde_json::from_slice(&bounded(response, METADATA_LIMIT)?).map_err(|_| Fault::Corrupt)
}

fn quota_denied(response: Response<Body>) -> bool {
    let Ok(value) = metadata::<serde_json::Value>(response) else {
        return false;
    };
    value["error"]["status"] == "RESOURCE_EXHAUSTED"
        || value["error"]["errors"].as_array().is_some_and(|errors| {
            errors.iter().any(|error| {
                matches!(
                    error["reason"].as_str(),
                    Some(
                        "quotaExceeded"
                            | "storageQuotaExceeded"
                            | "rateLimitExceeded"
                            | "userRateLimitExceeded"
                            | "dailyLimitExceeded"
                    )
                )
            })
        })
}
