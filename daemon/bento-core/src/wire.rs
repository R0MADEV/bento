//! How a JSON line crosses the daemon's socket. A keystroke is a few bytes:
//! with Nagle on, a second small write waits for the first one's ACK, and the
//! reader can't parse the line until its newline arrives, so every key and its
//! echo could wait tens of milliseconds. Each line goes out in one write, on a
//! socket that sends small writes at once.

use tokio::net::{TcpStream, ToSocketAddrs};

/// The bytes of one line as it is written: the text and its newline together.
pub fn framed(line: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(line.len() + 1);
    bytes.extend_from_slice(line.as_bytes());
    bytes.push(b'\n');
    bytes
}

/// Makes a socket send small writes without waiting.
pub fn quick(stream: &TcpStream) {
    // A socket that refuses the option still works, only slower.
    let _ = stream.set_nodelay(true);
}

/// Connects to the daemon on a socket that sends small writes at once.
pub async fn connect(addr: impl ToSocketAddrs) -> std::io::Result<TcpStream> {
    let stream = TcpStream::connect(addr).await?;
    quick(&stream);
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn a_line_goes_out_with_its_newline_in_one_buffer() {
        assert_eq!(framed("{\"cmd\":\"x\"}"), b"{\"cmd\":\"x\"}\n".to_vec());
    }

    #[tokio::test]
    async fn a_connection_to_the_daemon_sends_small_writes_at_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let stream = connect(listener.local_addr().unwrap()).await.unwrap();
        assert!(stream.nodelay().unwrap());
    }

    #[tokio::test]
    async fn an_accepted_socket_can_be_made_quick() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let _client = TcpStream::connect(listener.local_addr().unwrap()).await.unwrap();
        let (socket, _) = listener.accept().await.unwrap();
        quick(&socket);
        assert!(socket.nodelay().unwrap());
    }
}
