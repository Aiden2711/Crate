use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

// shortcut: piped shell runner (not full ConPTY/VT100 ANSI); upgrade to portable-pty + vte for interactive TUIs like vim/htop.
pub struct TerminalPanel {
    pub cwd: PathBuf,
    pub input: String,
    pub lines: Vec<String>,
    pub history: Vec<String>,
    history_idx: Option<usize>,
    running: Option<Child>,
    rx: Option<Receiver<String>>,
}

impl TerminalPanel {
    pub fn new(cwd: PathBuf) -> Self {
        Self {
            cwd,
            input: String::new(),
            lines: vec!["Crate shell ready. Type a command and press Enter.".into()],
            history: Vec::new(),
            history_idx: None,
            running: None,
            rx: None,
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some() || self.rx.is_some()
    }

    pub fn run_command(&mut self, raw: &str) {
        let cmd = raw.trim();
        if cmd.is_empty() {
            return;
        }
        self.history.push(cmd.to_owned());
        self.history_idx = None;
        self.push_line(format!("{} $ {cmd}", self.cwd.display()));

        if cmd == "clear" || cmd == "cls" {
            self.lines.clear();
            return;
        }
        if let Some(rest) = cmd.strip_prefix("cd ") {
            let target = rest.trim().trim_matches('"');
            let next = if target == ".." {
                self.cwd.parent().map(PathBuf::from).unwrap_or_else(|| self.cwd.clone())
            } else {
                let p = PathBuf::from(target);
                if p.is_absolute() { p } else { self.cwd.join(p) }
            };
            if next.is_dir() {
                self.cwd = next;
            } else {
                self.push_line(format!("cd: directory not found: {}", next.display()));
            }
            return;
        }

        self.kill_running();

        #[cfg(windows)]
        let mut proc_cmd = {
            let mut c = crate_core::command("cmd");
            c.args(["/C", cmd]);
            c
        };
        #[cfg(not(windows))]
        let mut proc_cmd = {
            let mut c = crate_core::command("sh");
            c.args(["-c", cmd]);
            c
        };

        let mut child = match proc_cmd
            .current_dir(&self.cwd)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                self.push_line(format!("spawn failed: {e}"));
                return;
            }
        };

        let (tx, rx) = mpsc::channel();
        if let Some(out) = child.stdout.take() {
            let tx_out = tx.clone();
            thread::spawn(move || forward(out, "", &tx_out));
        }
        if let Some(err) = child.stderr.take() {
            thread::spawn(move || forward(err, "[err] ", &tx));
        }
        self.running = Some(child);
        self.rx = Some(rx);
    }

    pub fn poll(&mut self) {
        let mut collected = Vec::new();
        if let Some(rx) = &self.rx {
            loop {
                match rx.try_recv() {
                    Ok(line) => collected.push(line),
                    Err(e) => {
                        // Both pipes closed: nothing more will arrive.
                        if e == mpsc::TryRecvError::Disconnected {
                            self.rx = None;
                        }
                        break;
                    }
                }
            }
        }
        for line in collected {
            self.push_line(line);
        }
        if let Some(child) = &mut self.running {
            if let Ok(Some(status)) = child.try_wait() {
                if !status.success() {
                    self.push_line(format!("[exit {}]", status.code().unwrap_or(-1)));
                }
                self.running = None;
            }
        }
    }

    pub fn kill_running(&mut self) {
        if let Some(mut c) = self.running.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.rx = None;
    }

    pub fn history_up(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let idx = match self.history_idx {
            None => self.history.len() - 1,
            Some(i) => i.saturating_sub(1),
        };
        self.history_idx = Some(idx);
        self.input = self.history[idx].clone();
    }

    pub fn history_down(&mut self) {
        let Some(idx) = self.history_idx else { return };
        if idx + 1 < self.history.len() {
            self.history_idx = Some(idx + 1);
            self.input = self.history[idx + 1].clone();
        } else {
            self.history_idx = None;
            self.input.clear();
        }
    }

    fn push_line(&mut self, line: String) {
        self.lines.push(line);
        const MAX_LINES: usize = 300;
        if self.lines.len() > MAX_LINES {
            let drop_n = self.lines.len() - MAX_LINES;
            self.lines.drain(0..drop_n);
        }
    }
}

impl Drop for TerminalPanel {
    fn drop(&mut self) {
        self.kill_running();
    }
}

/// Sends a pipe's lines on as they arrive, whatever their encoding.
fn forward(pipe: impl Read, prefix: &str, tx: &Sender<String>) {
    for mut line in BufReader::new(pipe).split(b'\n').map_while(Result::ok) {
        if line.last() == Some(&b'\r') {
            line.pop();
        }
        let _ = tx.send(format!("{prefix}{}", decode(line)));
    }
}

/// UTF-8 when the bytes are, otherwise the console's code page, which Windows programs write by default.
fn decode(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| from_console(e.as_bytes()))
}

#[cfg(windows)]
fn from_console(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP};
    // No code page turns one byte into more than one UTF-16 unit.
    let mut wide = vec![0u16; bytes.len()];
    let n = unsafe {
        MultiByteToWideChar(CP_OEMCP, 0, bytes.as_ptr(), bytes.len() as i32, wide.as_mut_ptr(), wide.len() as i32)
    };
    if n <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    String::from_utf16_lossy(&wide[..n as usize])
}

#[cfg(not(windows))]
fn from_console(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_after_non_utf8_bytes_still_arrive() {
        let (tx, rx) = mpsc::channel();
        forward(&b"one\r\nEstad\xa1sticas\r\n\xc3\xb1\nlast"[..], "", &tx);
        drop(tx);
        let lines: Vec<String> = rx.iter().collect();
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert!(lines[1].starts_with("Estad") && lines[1].ends_with("sticas"));
        assert_eq!((lines[0].as_str(), lines[2].as_str(), lines[3].as_str()), ("one", "\u{f1}", "last"));
    }
}
