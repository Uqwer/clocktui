//! Direct terminal input via `poll(2)` + `read(2)` on `/dev/tty` with a small pure key parser.
//!
//! Why not `crossterm::event::poll/read`: crossterm 0.29's Unix mio loop never breaks out on
//! `Ok(0)` EOF or `Err(EIO)` from a closed PTY master, spinning at 100% CPU forever. Reading our own
//! fd lets us handle `POLLHUP` / EOF / `EIO` explicitly and exit cleanly on terminal hangup.

use std::io::{self, Read};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PollReady {
    Readable,
    Hangup,
    Timeout,
}

fn poll_fd(fd: std::os::fd::RawFd, timeout_ms: i32) -> io::Result<PollReady> {
    let mut pfd = libc::pollfd {
        fd,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `pfd` points to a valid initialized `pollfd`; nfds is 1; pointer is stack-local.
    let ret = unsafe { libc::poll(&mut pfd as *mut libc::pollfd, 1, timeout_ms) };
    if ret > 0 {
        if pfd.revents & (libc::POLLHUP | libc::POLLERR | libc::POLLNVAL) != 0
            && pfd.revents & libc::POLLIN == 0
        {
            return Ok(PollReady::Hangup);
        }
        if pfd.revents & libc::POLLIN != 0 {
            return Ok(PollReady::Readable);
        }
        return Ok(PollReady::Timeout);
    }
    if ret == 0 {
        return Ok(PollReady::Timeout);
    }
    let err = io::Error::last_os_error();
    if err.kind() == io::ErrorKind::Interrupted {
        // EINTR from signal delivery (SIGWINCH/SIGTERM etc.): wake loop immediately to check flags.
        Ok(PollReady::Timeout)
    } else {
        Err(err)
    }
}

pub struct TtyInput {
    file: std::fs::File,
}

impl TtyInput {
    pub fn open() -> io::Result<Self> {
        let file = std::fs::OpenOptions::new().read(true).open("/dev/tty")?;
        Ok(Self { file })
    }

    fn raw_fd(&self) -> std::os::fd::RawFd {
        std::os::fd::AsRawFd::as_raw_fd(&self.file)
    }

    fn read_chunk(&mut self, buf: &mut Vec<u8>) -> io::Result<bool> {
        // Ok(false) = EOF or hangup error (EIO on PTY master close). Ok(true) = continue.
        let mut tmp = [0u8; 512];
        match self.file.read(&mut tmp) {
            Ok(0) => Ok(false),
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                Ok(true)
            }
            Err(e)
                if e.kind() == io::ErrorKind::Interrupted
                    || e.kind() == io::ErrorKind::WouldBlock =>
            {
                Ok(true)
            }
            Err(_) => Ok(false),
        }
    }

    /// Poll for key input up to `timeout_ms`. Returns `(keys, hangup)`.
    pub fn poll_keys(
        &mut self,
        timeout_ms: i32,
        buf: &mut Vec<u8>,
    ) -> io::Result<(Vec<KeyEvent>, bool)> {
        let buffered = drain_keys(buf, false);
        if !buffered.is_empty() {
            return Ok((buffered, false));
        }

        match poll_fd(self.raw_fd(), timeout_ms)? {
            PollReady::Hangup => return Ok((Vec::new(), true)),
            PollReady::Timeout => {
                let keys = drain_keys(buf, true);
                return Ok((keys, false));
            }
            PollReady::Readable => {}
        }

        if !self.read_chunk(buf)? {
            return Ok((Vec::new(), true));
        }

        // Disambiguate lone trailing ESC vs multi-byte sequence (25ms grace for SSH latency).
        if buf.last() == Some(&0x1b) {
            match poll_fd(self.raw_fd(), 25)? {
                PollReady::Readable => {
                    if !self.read_chunk(buf)? {
                        let keys = drain_keys(buf, true);
                        return Ok((keys, false));
                    }
                }
                _ => {
                    let keys = drain_keys(buf, true);
                    return Ok((keys, false));
                }
            }
        }

        Ok((drain_keys(buf, false), false))
    }
}

fn parse_xterm_modifiers(params: &str) -> KeyModifiers {
    let Some((_, mod_str)) = params.split_once(';') else {
        return KeyModifiers::NONE;
    };
    let Ok(m) = mod_str.parse::<u16>() else {
        return KeyModifiers::NONE;
    };
    if m == 0 {
        return KeyModifiers::NONE;
    }
    let bits = m - 1;
    let mut mods = KeyModifiers::NONE;
    if bits & 1 != 0 {
        mods |= KeyModifiers::SHIFT;
    }
    if bits & 2 != 0 {
        mods |= KeyModifiers::ALT;
    }
    if bits & 4 != 0 {
        mods |= KeyModifiers::CONTROL;
    }
    mods
}

fn arrow_from_byte(b: u8) -> Option<KeyCode> {
    match b {
        b'A' => Some(KeyCode::Up),
        b'B' => Some(KeyCode::Down),
        b'C' => Some(KeyCode::Right),
        b'D' => Some(KeyCode::Left),
        _ => None,
    }
}

/// Returns `None` if more bytes are needed (incomplete trailing sequence); otherwise
/// `Some(bytes_consumed)` (pushing 0 or 1 recognized key onto `out`).
fn step_into(buf: &[u8], allow_lone_esc: bool, out: &mut Vec<KeyEvent>) -> Option<usize> {
    let b = buf[0];
    if b == 0x1b {
        if buf.len() < 2 {
            if allow_lone_esc {
                out.push(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
                return Some(1);
            }
            return None;
        }
        let next = buf[1];
        if next == b'O' {
            // SS3 application-cursor keys (ESC O A/B/C/D).
            if buf.len() < 3 {
                return None;
            }
            if let Some(code) = arrow_from_byte(buf[2]) {
                out.push(KeyEvent::new(code, KeyModifiers::NONE));
            }
            return Some(3);
        }
        if next == b'[' {
            // CSI sequence: find final byte in 0x40..=0x7E.
            let mut j = 2;
            while j < buf.len() && !(0x40..=0x7e).contains(&buf[j]) {
                j += 1;
            }
            if j >= buf.len() {
                if buf.len() > 64 {
                    // Runaway malformed sequence: drop leading ESC to resync.
                    return Some(1);
                }
                return None;
            }
            let fin = buf[j];
            if let Some(code) = arrow_from_byte(fin) {
                let params = std::str::from_utf8(&buf[2..j]).unwrap_or("");
                out.push(KeyEvent::new(code, parse_xterm_modifiers(params)));
            }
            return Some(j + 1);
        }
        if next == 0x1b {
            // ESC ESC: emit one Esc now, reprocess second ESC on next step.
            out.push(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
            return Some(1);
        }
        if (0x20..=0x7e).contains(&next) {
            out.push(KeyEvent::new(
                KeyCode::Char(next as char),
                KeyModifiers::ALT,
            ));
            return Some(2);
        }
        out.push(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        return Some(1);
    }

    if b == b'\r' || b == b'\n' {
        out.push(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        return Some(1);
    }
    if b == b'\t' {
        out.push(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        return Some(1);
    }
    if b == 0x7f || b == 0x08 {
        out.push(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        return Some(1);
    }
    if (0x01..=0x1a).contains(&b) {
        let ch = (b'a' + (b - 1)) as char;
        out.push(KeyEvent::new(KeyCode::Char(ch), KeyModifiers::CONTROL));
        return Some(1);
    }
    if b.is_ascii() {
        out.push(KeyEvent::new(KeyCode::Char(b as char), KeyModifiers::NONE));
        return Some(1);
    }

    // UTF-8 character handling.
    match std::str::from_utf8(buf) {
        Ok(s) => {
            if let Some(c) = s.chars().next() {
                let len = c.len_utf8();
                out.push(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
                Some(len)
            } else {
                Some(1)
            }
        }
        Err(e) => {
            let valid = e.valid_up_to();
            if valid > 0 {
                if let Ok(s) = std::str::from_utf8(&buf[..valid]) {
                    for c in s.chars() {
                        out.push(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
                    }
                }
                Some(valid)
            } else if e.error_len().is_some() {
                Some(1) // invalid byte: skip and resync
            } else {
                None // incomplete multibyte char at end: wait for more bytes
            }
        }
    }
}

/// Parse all complete key units in `buf` (draining consumed bytes, leaving incomplete tail).
pub fn drain_keys(buf: &mut Vec<u8>, allow_lone_esc: bool) -> Vec<KeyEvent> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < buf.len() {
        match step_into(&buf[i..], allow_lone_esc, &mut out) {
            Some(consumed) if consumed > 0 => i += consumed,
            _ => break,
        }
    }
    if i > 0 {
        buf.drain(..i);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(keys: Vec<KeyEvent>) -> Vec<(KeyCode, KeyModifiers)> {
        keys.into_iter().map(|k| (k.code, k.modifiers)).collect()
    }

    #[test]
    fn parses_burst_arrows_and_single_bytes() {
        let mut buf = b"\x1b[B\x1b[B\x1b[A\x1bOC ".to_vec();
        buf.push(b'\r');
        buf.extend_from_slice(b"q? ");
        let keys = drain_keys(&mut buf, false);
        assert!(buf.is_empty(), "all complete bytes consumed");
        let got = codes(keys);
        assert_eq!(got[0], (KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(got[1], (KeyCode::Down, KeyModifiers::NONE));
        assert_eq!(got[2], (KeyCode::Up, KeyModifiers::NONE));
        assert_eq!(got[3], (KeyCode::Right, KeyModifiers::NONE)); // SS3 ESC O C
        assert_eq!(got[4], (KeyCode::Char(' '), KeyModifiers::NONE));
        assert_eq!(got[5], (KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(got[6], (KeyCode::Char('q'), KeyModifiers::NONE));
        assert_eq!(got[7], (KeyCode::Char('?'), KeyModifiers::NONE));
        assert_eq!(got.len(), 9);
    }

    #[test]
    fn partial_sequences_stay_buffered_until_complete() {
        let mut buf = vec![0x1b];
        assert!(drain_keys(&mut buf, false).is_empty());
        assert_eq!(buf.len(), 1);
        buf.extend_from_slice(b"[");
        assert!(drain_keys(&mut buf, false).is_empty());
        buf.push(b'C');
        let keys = drain_keys(&mut buf, false);
        assert_eq!(codes(keys), vec![(KeyCode::Right, KeyModifiers::NONE)]);
        assert!(buf.is_empty());
    }

    #[test]
    fn lone_esc_disambiguation_and_esc_esc() {
        let mut buf = vec![0x1b];
        assert!(drain_keys(&mut buf, false).is_empty());
        assert_eq!(
            codes(drain_keys(&mut buf, true)),
            vec![(KeyCode::Esc, KeyModifiers::NONE)]
        );
        assert!(buf.is_empty());

        let mut two = vec![0x1b, 0x1b];
        let keys = drain_keys(&mut two, true);
        assert_eq!(codes(keys).len(), 2);
        assert!(two.is_empty());
    }

    #[test]
    fn ctrl_bytes_and_modified_arrows_respect_modifiers() {
        let mut buf = vec![0x03, 0x11, 0x17, 0x14]; // Ctrl+C, Ctrl+Q, Ctrl+W, Ctrl+T
        buf.extend_from_slice(b"\x1b[1;5A"); // Ctrl+Up
        buf.extend_from_slice(b"\x1b[1;2D"); // Shift+Left
        let got = codes(drain_keys(&mut buf, false));
        assert_eq!(got[0], (KeyCode::Char('c'), KeyModifiers::CONTROL));
        assert_eq!(got[1], (KeyCode::Char('q'), KeyModifiers::CONTROL));
        assert_eq!(got[2], (KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(got[3], (KeyCode::Char('t'), KeyModifiers::CONTROL));
        assert_eq!(got[4], (KeyCode::Up, KeyModifiers::CONTROL));
        assert_eq!(got[5], (KeyCode::Left, KeyModifiers::SHIFT));
    }

    #[test]
    fn skips_bracketed_paste_and_resyncs_garbage() {
        let mut buf = b"\x1b[200~hello\x1b[201~q".to_vec();
        let keys = drain_keys(&mut buf, false);
        let got = codes(keys);
        // Paste markers skipped; printable text 'h' 'e' 'l' 'l' 'o' and 'q' emitted.
        assert_eq!(
            got.last().copied(),
            Some((KeyCode::Char('q'), KeyModifiers::NONE))
        );
        assert_eq!(got.len(), 6);
        assert!(buf.is_empty());
    }
}
