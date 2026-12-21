//! Appearance discovery for multiplayer servers without Helium's native channel.
//! One bounded worker per connection. Locally saved textures expire from the directory.
use crate::{auth, wardrove};
use std::{
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    io::Read,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
type Look = (u64, Arc<Vec<u8>>);
/// What one round trip brought back: the nearby players' looks, whether our own was accepted,
/// and which of the nearby players are Helium clients that chose to be seen.
struct Batch {
    looks: Vec<(u128, Look)>,
    published: bool,
    present: Vec<u128>,
}
type ResultBatch = Result<Batch, ()>;
struct Request {
    ids: Vec<u128>,
    /// Everyone asked about for presence: the nearby players and the whole player list.
    seen: Vec<u128>,
    visible: bool,
    result: mpsc::Receiver<ResultBatch>,
}
#[derive(Default)]
pub struct Directory {
    request: Option<Request>,
    after: Option<Instant>,
    publish_after: Option<Instant>,
    cursor: usize,
    seen_cursor: usize,
    /// Whether the directory last accepted us as visible (so that hiding withdraws us at once).
    announced: bool,
    pub looks: HashMap<u128, Look>,
    /// Players the directory lists as Helium clients, ourselves once it accepted us. A custom
    /// skin or cape never puts anyone here: only a client's own say-so, kept for minutes.
    pub present: HashSet<u128>,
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
/// The ids of a `/wardrove/present/` answer: whole 16-byte ids, each one asked for, none twice.
fn parse_present(buf: &[u8], asked: &[u128]) -> Result<Vec<u128>, ()> {
    if buf.len() % 16 != 0 {
        return Err(());
    }
    let mut present = Vec::new();
    for id in buf.chunks_exact(16) {
        let id = u128::from_be_bytes(id.try_into().unwrap());
        if !asked.contains(&id) || present.contains(&id) {
            return Err(());
        }
        present.push(id);
    }
    Ok(present)
}
/// Say who we are: our look (empty: just that we are a Helium client), and whether others may
/// show us as one. Hidden with an empty look withdraws us.
fn publish_look(
    agent: &ureq::Agent,
    origin: &str,
    publish: &Publish,
    bytes: &[u8],
    visible: bool,
) -> bool {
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
        .set("X-Helium-Visible", if visible { "1" } else { "0" })
        .send_bytes(bytes)
        .is_ok()
}
fn transfer_at(
    origin: &str,
    ids: &[u128],
    seen: &[u128],
    publish: Option<Publish>,
    visible: bool,
) -> ResultBatch {
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(6))
        .build();
    let published = publish.is_some_and(|publish| {
        let outfit = wardrove::outfit();
        let bytes = if wardrove::valid(&outfit) {
            outfit
        } else {
            Vec::new()
        };
        publish_look(&agent, origin, &publish, &bytes, visible)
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
    // Presence is best effort: a directory that does not know it yet only shows no marks.
    let present = if seen.is_empty() {
        Vec::new()
    } else {
        let list = seen
            .iter()
            .map(|id| format!("{id:032x}"))
            .collect::<Vec<_>>()
            .join(",");
        agent
            .get(&format!("{origin}/wardrove/present/{list}"))
            .call()
            .map_err(|_| ())
            .and_then(|response| read(response, seen.len() * 16))
            .and_then(|buf| parse_present(&buf, seen))
            .unwrap_or_default()
    };
    Ok(Batch {
        looks,
        published,
        present,
    })
}
fn transfer(ids: &[u128], seen: &[u128], publish: Option<Publish>, visible: bool) -> ResultBatch {
    let origin = origin().ok_or(())?;
    transfer_at(&origin, ids, seen, publish, visible)
}
impl Directory {
    /// Drop what we know of players no longer nearby (`ids`, sorted). We stay listed as present
    /// only while the directory holds us as visible.
    /// `ids` are the players nearby (their looks are kept), `seen` everyone in the player list too
    /// (their presence is kept); both sorted.
    fn forget_unseen(&mut self, ids: &[u128], seen: &[u128], own: u128) {
        self.looks.retain(|id, _| ids.binary_search(id).is_ok());
        let announced = self.announced;
        self.present
            .retain(|id| (*id == own && announced) || seen.binary_search(id).is_ok());
    }
    pub fn tick(
        &mut self,
        nearby: impl Iterator<Item = u128>,
        listed: impl Iterator<Item = u128>,
        own: u128,
        name: &str,
        session: Option<Arc<auth::AuthSession>>,
        visible: bool,
    ) {
        let now = Instant::now();
        if let Some(req) = &self.request {
            match req.result.try_recv() {
                Ok(Ok(batch)) => {
                    for id in &req.ids {
                        self.looks.remove(id);
                    }
                    for id in &req.seen {
                        self.present.remove(id);
                    }
                    self.looks.extend(batch.looks);
                    self.present.extend(batch.present);
                    if batch.published {
                        self.publish_after = Some(now + Duration::from_secs(90));
                        self.announced = req.visible;
                        if req.visible {
                            self.present.insert(own);
                        } else {
                            self.present.remove(&own);
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return,
                _ => {
                    self.looks.clear();
                    self.present.clear();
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
        let mut everyone: Vec<_> = ids
            .iter()
            .copied()
            .chain(listed.filter(|id| *id != own))
            .collect();
        everyone.sort_unstable();
        everyone.dedup();
        self.forget_unseen(&ids, &everyone, own);
        // Presence is a short answer: ask about up to 64 players, taking turns when more are listed.
        let mut seen = everyone;
        if seen.len() > 64 {
            let start = self.seen_cursor % seen.len();
            seen.rotate_left(start);
            self.seen_cursor = start + 64;
            seen.truncate(64);
        }
        if !ids.is_empty() {
            let start = self.cursor % ids.len();
            ids.rotate_left(start);
            self.cursor = start + 16;
            ids.truncate(16);
        }
        let has_look =
            crate::skins::offline_skin().is_some() || crate::skins::offline_cape().is_some();
        // Say something when the choice changed (see us, or be withdrawn at once), and every
        // 90 seconds while there is a look to show or we want to be seen.
        let wanted = visible != self.announced
            || (self.publish_after.is_none_or(|t| t <= now) && (has_look || visible));
        let publish = if wanted {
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
        let asked = seen.clone();
        if std::thread::Builder::new()
            .name("Helium appearances".into())
            .spawn(move || {
                let _ = tx.send(transfer(&requested, &asked, publish, visible));
            })
            .is_ok()
        {
            self.request = Some(Request {
                ids,
                seen,
                visible,
                result,
            });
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
    fn helium_offline_look_uses_the_challenge_bound_offline_endpoint() {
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
            true,
        ));
        let request = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        let head_end = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        let head = String::from_utf8_lossy(&request[..head_end]).to_ascii_lowercase();
        assert!(head.starts_with("put /wardrove/offline/look http/1.1\r\n"));
        assert!(head.contains("x-helium-player: offline_player\r\n"));
        assert!(head.contains("x-helium-challenge: helook0123456789abcdef0123456789abcdef\r\n"));
        assert!(head.contains("x-helium-visible: 1\r\n"));
        assert_eq!(&request[head_end..], look);
    }

    /// Serves the challenge, then records the publish request; returns the publish request.
    fn publish_once(visible: bool, bytes: &[u8]) -> Vec<u8> {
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
        let agent = ureq::AgentBuilder::new()
            .redirects(0)
            .timeout(Duration::from_secs(6))
            .build();
        assert!(publish_look(
            &agent,
            &origin,
            &Publish::Offline("Offline_Player".into()),
            bytes,
            visible,
        ));
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn helium_presence_alone_sends_no_textures_and_hiding_says_so() {
        for visible in [true, false] {
            let request = publish_once(visible, &[]);
            let head_end = request.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
            let head = String::from_utf8_lossy(&request[..head_end]).to_ascii_lowercase();
            assert!(head.starts_with("put /wardrove/offline/look http/1.1\r\n"));
            assert!(head.contains(if visible {
                "x-helium-visible: 1\r\n"
            } else {
                "x-helium-visible: 0\r\n"
            }));
            assert!(
                request[head_end..].is_empty(),
                "no skin or cape rides along"
            );
        }
    }

    #[test]
    fn helium_presence_list_holds_only_players_that_were_asked_about_once_each() {
        let (a, b, c) = (1u128, 2u128, 3u128);
        let wire = |ids: &[u128]| {
            ids.iter()
                .flat_map(|id| id.to_be_bytes())
                .collect::<Vec<_>>()
        };
        assert_eq!(parse_present(&wire(&[b, a]), &[a, b, c]), Ok(vec![b, a]));
        assert_eq!(parse_present(&[], &[a]), Ok(vec![]));
        // An id nobody asked for would let the service name strangers.
        assert_eq!(parse_present(&wire(&[9]), &[a, b]), Err(()));
        assert_eq!(parse_present(&wire(&[a, a]), &[a]), Err(()));
        assert_eq!(parse_present(&wire(&[a])[..15], &[a]), Err(()));
    }

    #[test]
    fn helium_players_who_left_are_forgotten_and_we_stay_listed_only_while_announced() {
        let own = 7u128;
        let mut directory = Directory::default();
        directory.looks.insert(1, keyed(vec![1]));
        directory.looks.insert(2, keyed(vec![2]));
        directory.present.extend([1, 2, own]);
        directory.announced = true;
        directory.forget_unseen(&[2], &[2, 5], own);
        assert_eq!(directory.looks.keys().copied().collect::<Vec<_>>(), [2]);
        // Listed but far away: no look is kept, presence is.
        directory.present.insert(5);
        directory.forget_unseen(&[2], &[2, 5], own);
        assert_eq!(directory.present, HashSet::from([2, 5, own]));
        // Hidden: the directory no longer lists us, so neither do we.
        directory.announced = false;
        directory.forget_unseen(&[2], &[2, 5], own);
        assert_eq!(directory.present, HashSet::from([2, 5]));
        // Left the player list: forgotten.
        directory.forget_unseen(&[2], &[2], own);
        assert_eq!(directory.present, HashSet::from([2]));
    }
}
