//! FTP adapter (ftp:// only): anonymous/password login, binary mode,
//! SIZE/MDTM/REST resume, passive data. FTPS unsupported: fails rather
//! than sending cleartext credentials.

use std::net::SocketAddr;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use async_trait::async_trait;
use bytes::Bytes;
use futures_core::Stream;
use pdm_core::{ByteRange, CancelToken, Capabilities, Protocol, ResourceInfo};
use pdm_protocol::{ByteStream, ProtocolAdapter, ProtocolError, TransferTarget};
use percent_encoding::percent_decode_str;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{lookup_host, TcpStream};
use tokio_util::io::ReaderStream;
use url::Url;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// Dead control socket must not hang transfer; every reply bounded,
/// dropped link surfaces as retryable timeout.
const CONTROL_TIMEOUT: Duration = Duration::from_secs(30);

pub struct FtpAdapter {
    connect_timeout: Duration,
}

impl Default for FtpAdapter {
    fn default() -> Self {
        Self {
            connect_timeout: CONNECT_TIMEOUT,
        }
    }
}

impl FtpAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.connect_timeout = timeout;
        self
    }

    async fn control(
        &self,
        url: &Url,
        auth: &pdm_protocol::Auth,
    ) -> Result<Control, ProtocolError> {
        let host = url
            .host_str()
            .ok_or_else(|| ProtocolError::Protocol("FTP URL has no host".to_string()))?;
        let port = url.port().unwrap_or(21);
        let address = resolve(host, port, self.connect_timeout).await?;
        let stream = tokio::time::timeout(self.connect_timeout, TcpStream::connect(address))
            .await
            .map_err(|_| ProtocolError::Timeout)?
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        // Small control commands must not sit in a retransmit queue behind
        // a stalled read buffer.
        let _ = stream.set_nodelay(true);
        let peer = stream
            .peer_addr()
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        let mut control = Control {
            reader: BufReader::new(stream),
            peer,
        };
        let greeting = control.read_reply().await?;
        if greeting.0 != 220 {
            return Err(ProtocolError::Protocol(format!(
                "FTP greeting was {}",
                greeting.0
            )));
        }

        let user = match auth {
            pdm_protocol::Auth::Basic { username, .. } => username.clone(),
            _ => url.username().to_string(),
        };
        let user = if user.is_empty() {
            "anonymous".to_string()
        } else {
            user
        };
        let password = match auth {
            pdm_protocol::Auth::Basic { password, .. } => password.clone(),
            _ => url.password().unwrap_or("anonymous@").to_string(),
        };

        let reply = control.command(&format!("USER {user}")).await?;
        match reply.0 {
            230 => {}
            331 => {
                let reply = control.command(&format!("PASS {password}")).await?;
                if reply.0 != 230 && reply.0 != 202 {
                    return Err(ProtocolError::Authentication(format!(
                        "FTP login failed ({})",
                        reply.0
                    )));
                }
            }
            530 => {
                return Err(ProtocolError::Authentication(
                    "FTP login refused".to_string(),
                ))
            }
            code => {
                return Err(ProtocolError::Protocol(format!(
                    "unexpected USER reply {code}"
                )))
            }
        }
        let reply = control.command("TYPE I").await?;
        if reply.0 != 200 {
            return Err(ProtocolError::Protocol(
                "FTP binary mode was refused".to_string(),
            ));
        }
        Ok(control)
    }
}

async fn resolve(host: &str, port: u16, timeout: Duration) -> Result<SocketAddr, ProtocolError> {
    let mut addresses = tokio::time::timeout(timeout, lookup_host((host, port)))
        .await
        .map_err(|_| ProtocolError::Timeout)?
        .map_err(|err| ProtocolError::Network(err.to_string()))?;
    addresses
        .next()
        .ok_or_else(|| ProtocolError::Network("FTP host has no address".to_string()))
}

#[async_trait]
impl ProtocolAdapter for FtpAdapter {
    fn protocol(&self) -> Protocol {
        Protocol::Ftp
    }

    async fn inspect(&self, target: &TransferTarget) -> Result<ResourceInfo, ProtocolError> {
        if target.url.scheme() != "ftp" {
            return Err(ProtocolError::Unsupported);
        }
        let path = remote_path(&target.url)?;
        let mut control = self.control(&target.url, &target.auth).await?;
        let size = match control.command(&format!("SIZE {path}")).await? {
            (213, text) => text.trim().parse::<u64>().ok(),
            (550, _) => None,
            (code, _) => {
                return Err(ProtocolError::Protocol(format!(
                    "FTP SIZE was refused ({code})"
                )))
            }
        };
        let modified = match control.command(&format!("MDTM {path}")).await? {
            (213, text) => Some(text.trim().to_string()),
            _ => None,
        };
        let resume = matches!(control.command("REST 0").await?.0, 350);
        let _ = control.command("QUIT").await;

        let mut capabilities = Capabilities::single_stream(size.is_some());
        capabilities.random_access = false;
        capabilities.ranges = false;
        capabilities.resume = resume;
        capabilities.parallel = false;
        capabilities.integrity_metadata = modified.is_some();

        Ok(ResourceInfo {
            protocol: Protocol::Ftp,
            requested_url: target.url.to_string(),
            final_url: target.url.to_string(),
            file_name: file_name(&path),
            content_type: None,
            total_bytes: size,
            capabilities,
            etag: None,
            last_modified: modified,
        })
    }

    async fn open(
        &self,
        target: &TransferTarget,
        range: Option<ByteRange>,
        cancel: CancelToken,
    ) -> Result<ByteStream, ProtocolError> {
        if target.url.scheme() != "ftp" {
            return Err(ProtocolError::Unsupported);
        }
        if cancel.is_cancelled() {
            return Err(ProtocolError::Canceled);
        }
        let path = remote_path(&target.url)?;
        let mut control = self.control(&target.url, &target.auth).await?;

        if let Some(range) = range {
            // FTP has no byte-range request: RESUME starts at offset,
            // stream runs to EOF.
            if range.end != u64::MAX {
                return Err(ProtocolError::RangeUnsupported);
            }
            if range.start > 0 {
                let reply = control.command(&format!("REST {}", range.start)).await?;
                if reply.0 != 350 {
                    return Err(ProtocolError::RangeUnsupported);
                }
            }
        }

        let data_address = passive(&mut control).await?;
        let socket = tokio::time::timeout(self.connect_timeout, TcpStream::connect(data_address))
            .await
            .map_err(|_| ProtocolError::Timeout)?
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        let _ = socket.set_nodelay(true);

        let reply = control.command(&format!("RETR {path}")).await?;
        if reply.0 != 150 && reply.0 != 125 {
            return Err(match reply.0 {
                550 => ProtocolError::NotFound,
                530 => ProtocolError::Authentication("FTP RETR refused".to_string()),
                _ => ProtocolError::Protocol(format!("FTP RETR failed ({})", reply.0)),
            });
        }

        // Server sends 226 when data closes; read it on background task
        // so data stream isn't blocked by control I/O.
        let mut control = control;
        tokio::spawn(async move {
            let _ = control.read_reply().await;
            let _ = control.command("QUIT").await;
        });

        let remaining = range.map(|range| range.len());
        Ok(Box::pin(FtpDataStream {
            inner: ReaderStream::new(socket),
            remaining,
            cancel,
            done: false,
        }))
    }
}

struct FtpDataStream {
    inner: ReaderStream<TcpStream>,
    remaining: Option<u64>,
    cancel: CancelToken,
    done: bool,
}

impl Stream for FtpDataStream {
    type Item = Result<Bytes, ProtocolError>;

    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        let this = self.get_mut();
        if this.done {
            return Poll::Ready(None);
        }
        if this.cancel.is_cancelled() {
            this.done = true;
            return Poll::Ready(Some(Err(ProtocolError::Canceled)));
        }
        if this.remaining == Some(0) {
            this.done = true;
            return Poll::Ready(None);
        }
        match Pin::new(&mut this.inner).poll_next(cx) {
            Poll::Ready(Some(Ok(bytes))) => {
                let bytes = match this.remaining {
                    Some(left) if (bytes.len() as u64) > left => {
                        let cut = left as usize;
                        this.remaining = Some(0);
                        bytes.slice(..cut)
                    }
                    Some(left) => {
                        this.remaining = Some(left - bytes.len() as u64);
                        bytes
                    }
                    None => bytes,
                };
                Poll::Ready(Some(Ok(bytes)))
            }
            Poll::Ready(Some(Err(err))) => {
                this.done = true;
                Poll::Ready(Some(Err(ProtocolError::Network(err.to_string()))))
            }
            Poll::Ready(None) => {
                this.done = true;
                Poll::Ready(None)
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

struct Control {
    reader: BufReader<TcpStream>,
    peer: SocketAddr,
}

impl Control {
    async fn read_reply(&mut self) -> Result<(u16, String), ProtocolError> {
        let mut line = String::new();
        let read = tokio::time::timeout(CONTROL_TIMEOUT, self.reader.read_line(&mut line))
            .await
            .map_err(|_| ProtocolError::Timeout)?
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        if read == 0 {
            return Err(ProtocolError::Network(
                "FTP control connection closed".to_string(),
            ));
        }
        if line.len() > 8192 {
            return Err(ProtocolError::Protocol("oversized FTP reply".to_string()));
        }
        let code = line
            .get(..3)
            .and_then(|value| value.parse::<u16>().ok())
            .ok_or_else(|| ProtocolError::Protocol("malformed FTP reply".to_string()))?;
        if line.as_bytes().get(3) == Some(&b'-') {
            // Multiline reply: read until "NNN " with the same code.
            for _ in 0..100 {
                line.clear();
                let read = tokio::time::timeout(CONTROL_TIMEOUT, self.reader.read_line(&mut line))
                    .await
                    .map_err(|_| ProtocolError::Timeout)?
                    .map_err(|err| ProtocolError::Network(err.to_string()))?;
                if read == 0 || line.len() > 8192 {
                    break;
                }
                if line.starts_with(&format!("{code} ")) {
                    break;
                }
            }
        }
        let text = line.get(4..).unwrap_or("").trim_end().to_string();
        Ok((code, text))
    }

    async fn command(&mut self, command: &str) -> Result<(u16, String), ProtocolError> {
        if command.contains(['\r', '\n', '\0']) {
            return Err(ProtocolError::Protocol(
                "control characters in FTP command".to_string(),
            ));
        }
        let stream = self.reader.get_mut();
        stream
            .write_all(format!("{command}\r\n").as_bytes())
            .await
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        stream
            .flush()
            .await
            .map_err(|err| ProtocolError::Network(err.to_string()))?;
        self.read_reply().await
    }
}

async fn passive(control: &mut Control) -> Result<SocketAddr, ProtocolError> {
    // Prefer EPSV (no address fields, no FTP bounce); fallback PASV, but
    // always connect to control peer's address, never server-named.
    let reply = control.command("EPSV").await?;
    if reply.0 == 229 {
        if let Some(port) = parse_epsv_port(&reply.1) {
            return Ok(SocketAddr::new(control.peer.ip(), port));
        }
    }
    let reply = control.command("PASV").await?;
    if reply.0 != 227 {
        return Err(ProtocolError::Protocol(format!(
            "FTP passive mode failed ({})",
            reply.0
        )));
    }
    let port = parse_pasv_port(&reply.1)
        .ok_or_else(|| ProtocolError::Protocol("malformed PASV reply".to_string()))?;
    Ok(SocketAddr::new(control.peer.ip(), port))
}

fn parse_epsv_port(reply: &str) -> Option<u16> {
    let start = reply.find('(')?;
    let end = reply[start..].find(')')? + start;
    let inner = &reply[start + 1..end];
    let delimiter = inner.chars().next()?;
    let mut parts = inner.split(delimiter);
    parts.next();
    parts.next();
    parts.next();
    parts.next()?.parse::<u16>().ok()
}

fn parse_pasv_port(reply: &str) -> Option<u16> {
    let start = reply.find('(')?;
    let end = reply[start..].find(')')? + start;
    let values: Vec<u32> = reply[start + 1..end]
        .split(',')
        .filter_map(|value| value.trim().parse::<u32>().ok())
        .collect();
    if values.len() != 6 || values.iter().any(|value| *value > 255) {
        return None;
    }
    u16::try_from(values[4] * 256 + values[5]).ok()
}

fn remote_path(url: &Url) -> Result<String, ProtocolError> {
    let path = percent_decode_str(url.path())
        .decode_utf8_lossy()
        .to_string();
    if path.is_empty() || path == "/" {
        return Err(ProtocolError::Protocol(
            "FTP URL has no file path".to_string(),
        ));
    }
    if path.contains(['\r', '\n', '\0']) {
        return Err(ProtocolError::Protocol(
            "control characters in FTP path".to_string(),
        ));
    }
    Ok(path.trim_start_matches('/').to_string())
}

fn file_name(path: &str) -> String {
    path.rsplit('/')
        .next()
        .map(pdm_core::safe_file_name)
        .unwrap_or_else(|| "download".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use tokio::net::TcpListener;

    const BODY: &[u8] = b"hello ftp payload";

    async fn serve() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(handle(socket));
            }
        });
        format!("ftp://user:pass@{address}/dir/file.bin")
    }

    async fn handle(socket: TcpStream) {
        let mut reader = BufReader::new(socket);
        let mut line = String::new();
        let mut data_listener: Option<TcpListener> = None;
        reader
            .get_mut()
            .write_all(b"220 test ready\r\n")
            .await
            .unwrap();
        loop {
            line.clear();
            if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                return;
            }
            let command = line.trim_end().to_string();
            let upper = command.to_ascii_uppercase();
            let response = if upper.starts_with("USER ") {
                "331 password required\r\n".to_string()
            } else if upper.starts_with("PASS ") {
                "230 logged in\r\n".to_string()
            } else if upper == "TYPE I" {
                "200 binary\r\n".to_string()
            } else if upper.starts_with("SIZE ") {
                format!("213 {}\r\n", BODY.len())
            } else if upper.starts_with("MDTM ") {
                "213 20240102030405\r\n".to_string()
            } else if upper.starts_with("REST ") {
                "350 restart accepted\r\n".to_string()
            } else if upper == "EPSV" {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let port = listener.local_addr().unwrap().port();
                data_listener = Some(listener);
                format!("229 Entering Extended Passive Mode (|||{port}|)\r\n")
            } else if upper.starts_with("RETR ") {
                let Some(listener) = data_listener.take() else {
                    reader
                        .get_mut()
                        .write_all(b"425 no data connection\r\n")
                        .await
                        .unwrap();
                    continue;
                };
                reader
                    .get_mut()
                    .write_all(b"150 opening data\r\n")
                    .await
                    .unwrap();
                let (mut data, _) = listener.accept().await.unwrap();
                data.write_all(BODY).await.unwrap();
                data.shutdown().await.unwrap();
                "226 transfer complete\r\n".to_string()
            } else if upper == "NOOP" {
                "200 ok\r\n".to_string()
            } else if upper == "QUIT" {
                let _ = reader.get_mut().write_all(b"221 bye\r\n").await;
                return;
            } else {
                "502 not implemented\r\n".to_string()
            };
            reader
                .get_mut()
                .write_all(response.as_bytes())
                .await
                .unwrap();
        }
    }

    #[tokio::test]
    async fn inspect_reports_size_and_resume() {
        let url = serve().await;
        let target = TransferTarget::new(Url::parse(&url).unwrap());
        let info = FtpAdapter::new().inspect(&target).await.unwrap();
        assert_eq!(info.protocol, Protocol::Ftp);
        assert_eq!(info.total_bytes, Some(BODY.len() as u64));
        assert!(info.capabilities.resume);
        assert!(info.capabilities.known_length);
        assert!(!info.capabilities.parallel);
        assert_eq!(info.file_name, "file.bin");
    }

    #[tokio::test]
    async fn open_streams_the_whole_file() {
        let url = serve().await;
        let target = TransferTarget::new(Url::parse(&url).unwrap());
        let mut stream = FtpAdapter::new()
            .open(&target, None, CancelToken::new())
            .await
            .unwrap();
        let mut bytes = Vec::new();
        while let Some(chunk) = stream.next().await {
            bytes.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(bytes, BODY);
    }

    #[tokio::test]
    async fn open_rejects_a_bounded_range() {
        let url = serve().await;
        let target = TransferTarget::new(Url::parse(&url).unwrap());
        let error = FtpAdapter::new()
            .open(&target, ByteRange::new(0, 3), CancelToken::new())
            .await
            .err()
            .expect("bounded range");
        assert!(matches!(error, ProtocolError::RangeUnsupported));
    }
}
