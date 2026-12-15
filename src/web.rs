use crate::auth::R;
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Child, Command, Stdio},
    sync::mpsc::{Receiver, channel},
    time::Duration,
};
pub struct Web {
    child: Child,
    rx: Receiver<String>,
    id: String,
    token: String,
}
impl Drop for Web {
    fn drop(&mut self) {
        self.child.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Web {
    pub fn launch(token: String, muted: bool) -> R<Self> {
        let dir = std::env::current_exe()
            .map_err(|_| "Путь к приложению")?
            .parent()
            .unwrap()
            .join("Playback");
        let mut cmd = Command::new(dir.join("Player.exe"));
        if muted {
            cmd.arg("test");
        }
        let mut child = cmd
            .creation_flags(0x08000000)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| "Не найден Playback/Player.exe")?;
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.starts_with("progress ") {
                    #[cfg(test)]
                    println!("{line}");
                    continue;
                }
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut web = Self {
            child,
            rx,
            id: String::new(),
            token: String::new(),
        };
        web.refresh(token);
        let msg = web
            .rx
            .recv_timeout(Duration::from_secs(30))
            .map_err(|_| "Нет ответа от WebView2")?;
        if let Some(id) = msg.strip_prefix("ready ") {
            web.id = id.into();
            Ok(web)
        } else {
            Err(reason(&msg))
        }
    }
    pub fn refresh(&mut self, token: String) {
        if self.token != token {
            if let Some(input) = self.child.stdin.as_mut() {
                let _ = writeln!(input, "{token}");
            }
            self.token = token
        }
    }
    pub fn device(&self) -> R<String> {
        match self.rx.try_recv() {
            Ok(s) if s.starts_with("ready ") => Ok(s[6..].into()),
            Ok(s) => Err(reason(&s)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Плеер остановлен".into()),
            _ => Ok(self.id.clone()),
        }
    }
}
fn reason(s: &str) -> String {
    match s {
        "auth" => "Войди повторно через Spotify",
        "account" => "Проверь подписку Premium",
        "gesture" => "WebView2 заблокировал автозапуск",
        "playback" => "Spotify не воспроизвёл трек",
        "offline" => "Плеер потерял соединение",
        _ => "Не удалось запустить Spotify SDK в WebView2",
    }
    .into()
}
