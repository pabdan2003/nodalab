//! An opt-in, loopback-only listener. No action can be launched from a file.
use super::*;
use iced::futures::channel::mpsc;
use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
const HOST: &str = "127.0.0.1:18766";

pub(crate) struct Bridge {
    token: String,
    path: PathBuf,
    active: Arc<AtomicBool>,
}
impl Drop for Bridge {
    fn drop(&mut self) {
        self.active.store(false, Ordering::Release);
        if fs::read_to_string(&self.path).ok().as_ref() == Some(&self.token) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn request(reader: &mut impl BufRead, token: &str) -> Result<Value, u16> {
    let mut lines = reader.by_ref().take(4096).lines();
    if !matches!(lines.next(),Some(Ok(ref s)) if s=="POST /v1/action HTTP/1.1" || s=="POST /v1/action HTTP/1.0")
    {
        return Err(404);
    }
    let mut length = None;
    let mut authorized = false;
    let mut local = false;
    loop {
        let s = lines.next().ok_or(400u16)?.map_err(|_| 400u16)?;
        if s.is_empty() {
            break;
        }
        let (k, v) = s.split_once(':').ok_or(400u16)?;
        let v = v.trim();
        match k.to_ascii_lowercase().as_str() {
            "host" if !local && v == HOST => local = true,
            "host" | "origin" | "transfer-encoding" => return Err(403),
            "authorization" => {
                let Some(got) = v.strip_prefix("Bearer ") else {
                    return Err(401);
                };
                let diff = got
                    .bytes()
                    .zip(token.bytes())
                    .fold(0, |b, (x, y)| b | (x ^ y));
                if authorized || got.len() != token.len() || diff != 0 {
                    return Err(401);
                }
                authorized = true;
            }
            "content-length" if length.is_none() => {
                length = Some(v.parse::<usize>().map_err(|_| 400u16)?)
            }
            "content-length" => return Err(400),
            _ => (),
        }
    }
    if !local || !authorized {
        return Err(401);
    }
    let mut data = vec![0; length.filter(|n| (1..=8192).contains(n)).ok_or(400u16)?];
    reader.read_exact(&mut data).map_err(|_| 400u16)?;
    serde_json::from_slice(&data).map_err(|_| 400)
}
fn serve(
    mut socket: TcpStream,
    token: &str,
    active: &Arc<AtomicBool>,
    tx: &mpsc::UnboundedSender<Msg>,
) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let (status, response) = match request(&mut BufReader::new(&socket), token) {
        Ok(data) => {
            let (reply, rx) = std::sync::mpsc::sync_channel(1);
            let call = Call {
                data,
                reply,
                active: active.clone(),
                deadline: Instant::now() + Duration::from_secs(90),
            };
            let _ = tx.unbounded_send(Msg::ToriiRequest(call));
            match rx.recv_timeout(Duration::from_secs(95)) {
                Ok(v) => (200, v),
                Err(_) => (504, json!({"error":"Tiempo agotado"})),
            }
        }
        Err(code) => (code, json!({"error":"Petición local rechazada"})),
    };
    let body = response.to_string();
    write!(
        socket,
        "HTTP/1.1 {status} {}\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        if status == 200 { "OK" } else { "Error" },
        body.len()
    )
}
pub(super) fn start(folder: PathBuf) -> io::Result<(Bridge, Task<Msg>)> {
    let listener = TcpListener::bind(HOST)?;
    listener.set_nonblocking(true)?;
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&folder)?;
    let info = folder.symlink_metadata()?;
    let mut file = tempfile::NamedTempFile::new_in(&folder)?;
    if !info.is_dir() || info.mode() & 0o077 != 0 || info.uid() != file.as_file().metadata()?.uid()
    {
        return Err(io::Error::other("La carpeta de conexión debe ser privada"));
    }
    let mut bytes = [0u8; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    use base64::Engine;
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    let path = folder.join("connection");
    file.write_all(token.as_bytes())?;
    file.persist(&path)?;
    let (tx, rx) = mpsc::unbounded();
    let active = Arc::new(AtomicBool::new(true));
    let bridge = Bridge {
        active: active.clone(),
        token: token.clone(),
        path,
    };
    thread::Builder::new()
        .name("nodalab-local".into())
        .spawn(move || {
            while active.load(Ordering::Acquire) && !tx.is_closed() {
                match listener.accept() {
                    Ok((socket, _)) => {
                        let _ = serve(socket, &token, &active, &tx);
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(35))
                    }
                    Err(_) => break,
                }
            }
        })?;
    Ok((bridge, Task::run(rx, |msg| msg)))
}
#[test]
fn authenticated_loopback_only() {
    let req = "POST /v1/action HTTP/1.1\r\nHost: 127.0.0.1:18766\r\nAuthorization: Bearer test\r\nContent-Length: 2\r\n\r\n{}";
    assert_eq!(request(&mut req.as_bytes(), "test"), Ok(json!({})));
    for bad in [
        req.replace("test", "fail"),
        req.replace("Host:", "Origin:"),
        req.replace("127.0.0.1", "host"),
        req.replace("Length: 2", "Length: 8222"),
        req.replace("POST", "GET"),
    ] {
        assert!(request(&mut bad.as_bytes(), "test").is_err());
    }
}
