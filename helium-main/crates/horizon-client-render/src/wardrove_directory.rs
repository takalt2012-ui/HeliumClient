//! Appearance discovery for multiplayer servers without Helium's native channel.
//! One bounded worker per connection. Locally saved textures expire from the directory.
use crate::{auth, wardrove};
use std::{
    collections::HashMap,
    hash::{Hash, Hasher},
    io::Read,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
type Look = (u64, Arc<Vec<u8>>);
type ResultBatch = Result<(Vec<(u128, Look)>, bool), ()>;
struct Request {
    ids: Vec<u128>,
    result: mpsc::Receiver<ResultBatch>,
}
#[derive(Default)]
pub struct Directory {
    request: Option<Request>,
    after: Option<Instant>,
    publish_after: Option<Instant>,
    cursor: usize,
    pub looks: HashMap<u128, Look>,
}
fn origin() -> Option<String> {
    let value = std::env::var("HELIUM_NETWORK_ORIGIN")
        .unwrap_or_else(|_| "https://network.client.playhelium.click".into());
    let url = url::Url::parse(&value).ok()?;
    if url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !(url.scheme() == "https"
            || (url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))))
    {
        return None;
    }
    Some(value.trim_end_matches('/').into())
}
pub fn keyed(bytes: Vec<u8>) -> Look {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    (h.finish(), Arc::new(bytes))
}
fn read(response: ureq::Response, limit: usize) -> Result<Vec<u8>, ()> {
    let mut output = Vec::new();
    response
        .into_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut output)
        .map_err(|_| ())?;
    if output.len() > limit {
        return Err(());
    }
    Ok(output)
}
#[derive(Clone)]
enum Publish {
    Verified(Arc<auth::AuthSession>),
    Offline(String),
}
fn publish_look(agent: &ureq::Agent, origin: &str, publish: &Publish, bytes: &[u8]) -> bool {
    let response = match agent.post(&format!("{origin}/wardrove/challenge")).call() {
        Ok(response) => response,
        Err(_) => return false,
    };
    let Ok(challenge) =
        read(response, 38).and_then(|bytes| String::from_utf8(bytes).map_err(|_| ()))
    else {
        return false;
    };
    if !challenge
        .strip_prefix("helook")
        .is_some_and(|s| s.len() == 32 && s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return false;
    }
    let (path, name) = match publish {
        Publish::Verified(account) => {
            if auth::join_server(account, &challenge).is_err() {
                return false;
            }
            ("/wardrove/look", account.name.as_str())
        }
        Publish::Offline(name) => ("/wardrove/offline/look", name.as_str()),
    };
    agent
        .put(&format!("{origin}{path}"))
        .set("X-Helium-Player", name)
        .set("X-Helium-Challenge", &challenge)
        .send_bytes(bytes)
        .is_ok()
}
fn transfer_at(origin: &str, ids: &[u128], publish: Option<Publish>) -> ResultBatch {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(6))
        .build();
    let published = publish.is_some_and(|publish| {
        let bytes = wardrove::outfit();
        wardrove::valid(&bytes) && publish_look(&agent, origin, &publish, &bytes)
    });
    let mut looks = Vec::new();
    if !ids.is_empty() {
        let list = ids
            .iter()
            .map(|id| format!("{id:032x}"))
            .collect::<Vec<_>>()
            .join(",");
        let buf = read(
            agent
                .get(&format!("{origin}/wardrove/nearby/{list}"))
                .call()
                .map_err(|_| ())?,
            ids.len() * (19 + wardrove::SKIN + wardrove::CAPE),
        )?;
        let mut rest = &buf[..];
        while !rest.is_empty() {
            let (hdr, tail) = rest.split_at_checked(18).ok_or(())?;
            let id = u128::from_be_bytes(hdr[..16].try_into().unwrap());
            let (data, remaining) = tail
                .split_at_checked(u16::from_be_bytes([hdr[16], hdr[17]]) as usize)
                .ok_or(())?;
            if !ids.contains(&id)
                || looks.iter().any(|(seen, _)| *seen == id)
                || !wardrove::valid(data)
            {
                return Err(());
            }
            looks.push((id, keyed(data.to_vec())));
            rest = remaining;
        }
    }
    Ok((looks, published))
}
fn transfer(ids: &[u128], publish: Option<Publish>) -> ResultBatch {
    let origin = origin().ok_or(())?;
    transfer_at(&origin, ids, publish)
}
impl Directory {
    pub fn tick(
        &mut self,
        nearby: impl Iterator<Item = u128>,
        own: u128,
        name: &str,
        session: Option<Arc<auth::AuthSession>>,
    ) {
        let now = Instant::now();
        if let Some(req) = &self.request {
            match req.result.try_recv() {
                Ok(Ok((looks, published))) => {
                    for id in &req.ids {
                        self.looks.remove(id);
                    }
                    self.looks.extend(looks);
                    if published {
                        self.publish_after = Some(now + Duration::from_secs(90));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                _ => {
                    self.looks.clear();
                    self.after = Some(now + Duration::from_secs(60));
                }
            }
            self.request = None;
        }
        if self.after.is_some_and(|time| time > now) {
            return;
        }
        self.after = Some(now + Duration::from_secs(15));
        let mut ids: Vec<_> = nearby.filter(|id| *id != own).collect();
        ids.sort_unstable();
        ids.dedup();
        self.looks.retain(|id, _| ids.binary_search(id).is_ok());
        if !ids.is_empty() {
            let start = self.cursor % ids.len();
            ids.rotate_left(start);
            self.cursor = start + 16;
            ids.truncate(16);
        }
        let publish = if self.publish_after.is_none_or(|t| t <= now)
            && (crate::skins::offline_skin().is_some() || crate::skins::offline_cape().is_some())
        {
            match session {
                Some(session) => Some(Publish::Verified(session)),
                None if !name.is_empty() && own == horizon_protocol::crypto::offline_uuid(name) => {
                    Some(Publish::Offline(name.to_owned()))
                }
                None => None,
            }
        } else {
            None
        };
        if ids.is_empty() && publish.is_none() {
            return;
        }
        let (tx, result) = mpsc::channel();
        let requested = ids.clone();
        if std::thread::Builder::new()
            .name("Helium appearances".into())
            .spawn(move || {
                let _ = tx.send(transfer(&requested, publish));
            })
            .is_ok()
        {
            self.request = Some(Request { ids, result });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    fn read_request(stream: &mut TcpStream) -> Vec<u8> {
        let mut data = Vec::new();
        let mut buf = [0u8; 4096];
        let head_end = loop {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0);
            data.extend_from_slice(&buf[..n]);
            if let Some(at) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                break at + 4;
            }
        };
        let head = String::from_utf8_lossy(&data[..head_end]).to_ascii_lowercase();
        let length = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .map_or(0, |value| value.trim().parse::<usize>().unwrap());
        while data.len() < head_end + length {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0);
            data.extend_from_slice(&buf[..n]);
        }
        data.truncate(head_end + length);
        data
    }

    #[test]
    fn offline_look_uses_the_challenge_bound_offline_endpoint() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for i in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let request = read_request(&mut stream);
                let (status, body): (&str, &[u8]) = if i == 0 {
                    ("200 OK", b"helook0123456789abcdef0123456789abcdef")
                } else {
                    tx.send(request).unwrap();
                    ("204 No Content", b"")
                };
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .unwrap();
                stream.write_all(body).unwrap();
            }
        });
        let mut look = vec![0u8; 1 + wardrove::SKIN];
        look[0] = 1;
        look[17] = 42;
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(6))
            .build();
        assert!(publish_look(
            &agent,
            &origin,
            &Publish::Offline("Offline_Player".into()),
            &look,
        ));
        let request = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let head_end = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let head = String::from_utf8_lossy(&request[..head_end]).to_ascii_lowercase();
        assert!(head.starts_with("put /wardrove/offline/look http/1.1\r\n"));
        assert!(head.contains("x-helium-player: offline_player\r\n"));
        assert!(head.contains("x-helium-challenge: helook0123456789abcdef0123456789abcdef\r\n"));
        assert_eq!(&request[head_end..], look);
    }
}
