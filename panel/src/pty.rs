use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::ws::{Message, WebSocket};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::drivers::{home_dir, SystemDriver};

const DEMO_PROMPT: &str = "server@poco-server:~$ ";

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ClientTerminalMsg {
    Input { data: String },
    Resize { cols: u16, rows: u16 },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum ServerTerminalMsg {
    Output { data: String },
    Exit { code: i32 },
}

async fn send_server_msg(socket: &mut WebSocket, msg: &ServerTerminalMsg) -> bool {
    let Ok(payload) = serde_json::to_string(msg) else {
        return false;
    };
    socket.send(Message::Text(payload.into())).await.is_ok()
}

pub async fn handle_terminal_socket(socket: WebSocket, driver: Arc<dyn SystemDriver>) {
    if driver.mode() == "demo" {
        run_demo_shell(socket, driver).await;
    } else {
        run_live_pty(socket).await;
    }
}

// ---------------------------------------------------------------------------
// Demo Mode: Interactive Line-Buffered Simulated POCO F4 Bash Shell
// ---------------------------------------------------------------------------

enum DemoCmdResult {
    Output(String),
    Clear,
    Exit,
}

fn eval_demo_command(cmd: &str, driver: &Arc<dyn SystemDriver>) -> DemoCmdResult {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return DemoCmdResult::Output(String::new());
    }

    match trimmed {
        "exit" | "logout" => DemoCmdResult::Exit,
        "clear" => DemoCmdResult::Clear,
        "help" => DemoCmdResult::Output(
            concat!(
                "POCO F4 Home Server — Demo Shell Commands:\r\n",
                "  help                       Tampilkan daftar perintah ini\r\n",
                "  ls [-la]                   Daftar file direktori home\r\n",
                "  pwd                        Tampilkan direktori aktif\r\n",
                "  whoami                     Tampilkan user aktif\r\n",
                "  uname -a                   Informasi kernel Linux & arsitektur\r\n",
                "  uptime                     Waktu aktif & beban sistem\r\n",
                "  free -h                    Penggunaan RAM & ZRAM\r\n",
                "  df -h                      Penggunaan ruang penyimpanan\r\n",
                "  docker ps                  Daftar container Docker aktif\r\n",
                "  hermes doctor              Diagnostik kesehatan Hermes Agent\r\n",
                "  cat /proc/bypass_charging  Status hardware bypass charging\r\n",
                "  clear                      Bersihkan layar terminal\r\n",
                "  exit                       Tutup sesi terminal\r\n",
            )
            .to_string(),
        ),
        "pwd" => DemoCmdResult::Output("/home/server\r\n".to_string()),
        "whoami" => DemoCmdResult::Output("server\r\n".to_string()),
        "uname" => DemoCmdResult::Output("Linux\r\n".to_string()),
        "uname -a" => DemoCmdResult::Output(
            "Linux poco-server 4.19.325-Ki-Kernel-munch #1 SMP PREEMPT aarch64 GNU/Linux\r\n"
                .to_string(),
        ),
        "ls" => DemoCmdResult::Output(
            "backups  logs  poco-f4-homeserver  scripts  stacks\r\n".to_string(),
        ),
        "ls -l" | "ls -la" | "ls -al" | "ll" => DemoCmdResult::Output(
            concat!(
                "total 36\r\n",
                "drwxr-xr-x 7 server server 4096 Dec 24 08:00 .\r\n",
                "drwxr-xr-x 3 root   root   4096 Dec 20 03:12 ..\r\n",
                "drwxr-xr-x 2 server server 4096 Dec 23 03:00 backups\r\n",
                "drwxr-xr-x 2 server server 4096 Dec 24 04:00 logs\r\n",
                "drwxr-xr-x 7 server server 4096 Dec 24 07:45 poco-f4-homeserver\r\n",
                "drwxr-xr-x 2 server server 4096 Dec 21 11:20 scripts\r\n",
                "drwxr-xr-x 3 server server 4096 Dec 23 20:34 stacks\r\n",
            )
            .to_string(),
        ),
        "free" | "free -h" => DemoCmdResult::Output(
            concat!(
                "               total        used        free      shared  buff/cache   available\r\n",
                "Mem:           7.5Gi       2.3Gi       3.4Gi       124Mi       1.8Gi       4.9Gi\r\n",
                "Swap:          3.0Gi       384Mi       2.6Gi\r\n",
            )
            .to_string(),
        ),
        "df" | "df -h" => DemoCmdResult::Output(
            concat!(
                "Filesystem      Size  Used Avail Use% Mounted on\r\n",
                "/dev/sda21      227G   29G  187G  13% /\r\n",
                "tmpfs           3.8G   12M  3.8G   1% /run\r\n",
                "/dev/zram0      3.0G  384M  2.6G  13% [SWAP]\r\n",
            )
            .to_string(),
        ),
        "docker ps" | "docker ps -a" => {
            let show_all = trimmed.contains("-a");
            let services = driver.get_services();
            let mut out = String::from(
                "CONTAINER ID   IMAGE                      STATUS                  NAMES\r\n",
            );
            for (idx, c) in services.docker.iter().enumerate() {
                if !show_all && c.state != "running" {
                    continue;
                }
                let fake_id = format!("a{:02}f9c{:02}b4d{:02}", idx + 1, idx + 3, idx + 7);
                out.push_str(&format!(
                    "{:<14} {:<26} {:<23} {}\r\n",
                    fake_id, c.image, c.status, c.name
                ));
            }
            DemoCmdResult::Output(out)
        }
        "hermes doctor" => DemoCmdResult::Output(
            concat!(
                "Hermes Agent Diagnostics (POCO F4 ARM64)\r\n",
                "[PASS] Python runtime 3.12.3\r\n",
                "[PASS] Custom endpoint http://127.0.0.1:20128/v1 reachable (11ms)\r\n",
                "[PASS] systemd service hermes-webui: active\r\n",
                "[PASS] systemd service hermes-gateway: active\r\n",
                "[PASS] Hardware bypass charging: enabled\r\n",
                "All checks passed.\r\n",
            )
            .to_string(),
        ),
        "cat /proc/bypass_charging" => {
            let ov = driver.get_overview();
            let val = if ov.battery.bypass_charging { "1" } else { "0" };
            DemoCmdResult::Output(format!("{val}\r\n"))
        }
        "cat /proc/fast_charge" => {
            let ov = driver.get_overview();
            let val = if ov.battery.fast_charge { "1" } else { "0" };
            DemoCmdResult::Output(format!("{val}\r\n"))
        }
        "cat /proc/ki_profile" => {
            let ov = driver.get_overview();
            DemoCmdResult::Output(format!("{}\r\n", ov.battery.ki_profile))
        }
        "uptime" => {
            let ov = driver.get_overview();
            let days = ov.uptime_seconds / 86_400;
            let hours = (ov.uptime_seconds % 86_400) / 3600;
            let mins = (ov.uptime_seconds % 3600) / 60;
            DemoCmdResult::Output(format!(
                " 12:30:00 up {days} days, {hours:02}:{mins:02},  1 user,  load average: {:.2}, {:.2}, {:.2}\r\n",
                ov.load_avg[0], ov.load_avg[1], ov.load_avg[2]
            ))
        }
        other => {
            let bin = other.split_whitespace().next().unwrap_or(other);
            DemoCmdResult::Output(format!(
                "bash: {bin}: command not found (mode demo — ketik 'help' untuk daftar perintah)\r\n"
            ))
        }
    }
}

async fn run_demo_shell(mut socket: WebSocket, driver: Arc<dyn SystemDriver>) {
    let banner = format!(
        "POCO F4 Home Server (Ubuntu 24.04 ARM64 — Demo Shell)\r\nKetik 'help' untuk daftar perintah.\r\n{DEMO_PROMPT}"
    );
    if !send_server_msg(&mut socket, &ServerTerminalMsg::Output { data: banner }).await {
        return;
    }

    let mut line_buf = String::new();
    let mut skip_next_lf = false;

    while let Some(frame) = socket.recv().await {
        let Ok(msg) = frame else {
            break;
        };
        match msg {
            Message::Text(txt) => {
                let Ok(parsed) = serde_json::from_str::<ClientTerminalMsg>(&txt) else {
                    continue;
                };
                match parsed {
                    ClientTerminalMsg::Resize { .. } => {}
                    ClientTerminalMsg::Input { data } => {
                        let mut out = String::new();
                        let mut should_exit = false;

                        for ch in data.chars() {
                            if skip_next_lf {
                                skip_next_lf = false;
                                if ch == '\n' {
                                    continue;
                                }
                            }
                            match ch {
                                '\r' | '\n' => {
                                    if ch == '\r' {
                                        skip_next_lf = true;
                                    }
                                    out.push_str("\r\n");
                                    let cmd = std::mem::take(&mut line_buf);
                                    match eval_demo_command(&cmd, &driver) {
                                        DemoCmdResult::Output(text) => {
                                            out.push_str(&text);
                                            out.push_str(DEMO_PROMPT);
                                        }
                                        DemoCmdResult::Clear => {
                                            out.push_str("\x1b[2J\x1b[H");
                                            out.push_str(DEMO_PROMPT);
                                        }
                                        DemoCmdResult::Exit => {
                                            out.push_str("logout\r\n");
                                            should_exit = true;
                                            break;
                                        }
                                    }
                                }
                                '\x7f' | '\x08' => {
                                    if line_buf.pop().is_some() {
                                        out.push_str("\x08 \x08");
                                    }
                                }
                                '\x03' => {
                                    line_buf.clear();
                                    out.push_str("^C\r\n");
                                    out.push_str(DEMO_PROMPT);
                                }
                                '\x04' => {
                                    if line_buf.is_empty() {
                                        out.push_str("logout\r\n");
                                        should_exit = true;
                                        break;
                                    }
                                }
                                c if !c.is_control() || c == '\t' => {
                                    if line_buf.len() < 4096 {
                                        line_buf.push(c);
                                        out.push(c);
                                    }
                                }
                                _ => {}
                            }
                        }

                        if !out.is_empty()
                            && !send_server_msg(
                                &mut socket,
                                &ServerTerminalMsg::Output { data: out },
                            )
                            .await
                        {
                            break;
                        }
                        if should_exit {
                            let _ =
                                send_server_msg(&mut socket, &ServerTerminalMsg::Exit { code: 0 })
                                    .await;
                            let _ = socket.send(Message::Close(None)).await;
                            break;
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// Live Mode: Real Linux PTY using libc::openpty + setsid + TIOCSCTTY + TIOCSWINSZ
// ---------------------------------------------------------------------------

enum PtyWriteCmd {
    Input(String),
    Resize { cols: u16, rows: u16 },
}

struct LivePtySpawn {
    child: Child,
    read_file: File,
    write_file: File,
}

fn spawn_real_pty() -> io::Result<LivePtySpawn> {
    let mut master_fd: libc::c_int = -1;
    let mut slave_fd: libc::c_int = -1;
    let mut ws = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };

    let rc = unsafe {
        libc::openpty(
            &mut master_fd,
            &mut slave_fd,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut ws,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }

    // Set close-on-exec on master_fd so child doesn't inherit it
    unsafe {
        libc::fcntl(master_fd, libc::F_SETFD, libc::FD_CLOEXEC);
    }

    let home = home_dir();
    let shell_path = if Path::new("/bin/bash").is_file() {
        "/bin/bash"
    } else {
        "/bin/sh"
    };

    let mut cmd = Command::new(shell_path);
    if shell_path == "/bin/bash" {
        cmd.arg("-l");
    }
    if home.is_dir() {
        cmd.current_dir(&home);
    }
    cmd.env("HOME", &home)
        .env("TERM", "xterm-256color")
        .env("COLORTERM", "truecolor");

    let master_for_child = master_fd;
    let slave_for_child = slave_fd;

    // SAFETY: pre_exec runs in the forked child before exec; only async-signal-safe syscalls are called.
    unsafe {
        cmd.pre_exec(move || {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::ioctl(slave_for_child, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::dup2(slave_for_child, 0) == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::dup2(slave_for_child, 1) == -1 {
                return Err(io::Error::last_os_error());
            }
            if libc::dup2(slave_for_child, 2) == -1 {
                return Err(io::Error::last_os_error());
            }
            if slave_for_child > 2 {
                libc::close(slave_for_child);
            }
            if master_for_child > 2 {
                libc::close(master_for_child);
            }
            Ok(())
        });
    }

    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            unsafe {
                libc::close(master_fd);
                libc::close(slave_fd);
            }
            return Err(e);
        }
    };

    // Parent no longer needs the slave side
    unsafe {
        libc::close(slave_fd);
    }

    let write_fd = unsafe { libc::dup(master_fd) };
    if write_fd == -1 {
        let err = io::Error::last_os_error();
        unsafe {
            libc::close(master_fd);
        }
        let mut child = child;
        reap_child(&mut child);
        return Err(err);
    }
    unsafe {
        libc::fcntl(write_fd, libc::F_SETFD, libc::FD_CLOEXEC);
    }

    let read_file = unsafe { File::from_raw_fd(master_fd) };
    let write_file = unsafe { File::from_raw_fd(write_fd) };

    Ok(LivePtySpawn {
        child,
        read_file,
        write_file,
    })
}

fn reap_child(child: &mut Child) -> i32 {
    if let Ok(Some(status)) = child.try_wait() {
        return status.code().unwrap_or(0);
    }
    let pid = child.id() as libc::pid_t;
    if pid > 0 {
        // Send SIGHUP & SIGTERM to the PTY session process group and child PID
        unsafe {
            libc::kill(-pid, libc::SIGHUP);
            libc::kill(-pid, libc::SIGTERM);
            libc::kill(pid, libc::SIGTERM);
        }
    }
    let deadline = Instant::now() + Duration::from_millis(300);
    while Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return status.code().unwrap_or(0);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    if pid > 0 {
        unsafe {
            libc::kill(-pid, libc::SIGKILL);
            libc::kill(pid, libc::SIGKILL);
        }
    }
    child
        .wait()
        .ok()
        .and_then(|s| s.code())
        .unwrap_or(-1)
}

fn drain_valid_utf8(pending: &mut Vec<u8>) -> String {
    match std::str::from_utf8(pending) {
        Ok(valid) => {
            let s = valid.to_string();
            pending.clear();
            s
        }
        Err(err) => {
            let valid_up_to = err.valid_up_to();
            let mut out = String::new();
            if valid_up_to > 0 {
                out.push_str(std::str::from_utf8(&pending[..valid_up_to]).unwrap_or_default());
                pending.drain(..valid_up_to);
            }
            if let Some(invalid_len) = err.error_len() {
                out.push('\u{FFFD}');
                let drain_n = invalid_len.min(pending.len());
                pending.drain(..drain_n);
            }
            out
        }
    }
}

async fn run_live_pty(mut socket: WebSocket) {
    let spawned = match tokio::task::spawn_blocking(spawn_real_pty).await {
        Ok(Ok(s)) => s,
        Ok(Err(e)) => {
            let _ = send_server_msg(
                &mut socket,
                &ServerTerminalMsg::Output {
                    data: format!("Gagal membuka PTY shell: {e}\r\n"),
                },
            )
            .await;
            let _ = send_server_msg(&mut socket, &ServerTerminalMsg::Exit { code: 1 }).await;
            return;
        }
        Err(e) => {
            let _ = send_server_msg(
                &mut socket,
                &ServerTerminalMsg::Output {
                    data: format!("Error internal PTY: {e}\r\n"),
                },
            )
            .await;
            let _ = send_server_msg(&mut socket, &ServerTerminalMsg::Exit { code: 1 }).await;
            return;
        }
    };

    let LivePtySpawn {
        mut child,
        mut read_file,
        mut write_file,
    } = spawned;

    let (tx_out, mut rx_out) = mpsc::channel::<String>(64);
    let (tx_in, mut rx_in) = mpsc::channel::<PtyWriteCmd>(64);

    // Blocking PTY reader thread -> sends UTF-8 chunks to WS loop
    let reader_handle = tokio::task::spawn_blocking(move || {
        let mut buf = [0u8; 4096];
        let mut pending = Vec::new();
        loop {
            match read_file.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    pending.extend_from_slice(&buf[..n]);
                    let chunk = drain_valid_utf8(&mut pending);
                    if !chunk.is_empty() && tx_out.blocking_send(chunk).is_err() {
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(_) => break, // Linux returns EIO when slave side closes
            }
        }
        if !pending.is_empty() {
            let tail = String::from_utf8_lossy(&pending).to_string();
            let _ = tx_out.blocking_send(tail);
        }
    });

    // Blocking PTY writer + ioctl(TIOCSWINSZ) thread
    let writer_handle = tokio::task::spawn_blocking(move || {
        while let Some(cmd) = rx_in.blocking_recv() {
            match cmd {
                PtyWriteCmd::Input(data) => {
                    if write_file.write_all(data.as_bytes()).is_err() {
                        break;
                    }
                    let _ = write_file.flush();
                }
                PtyWriteCmd::Resize { cols, rows } => {
                    let ws = libc::winsize {
                        ws_row: rows.clamp(4, 200),
                        ws_col: cols.clamp(10, 500),
                        ws_xpixel: 0,
                        ws_ypixel: 0,
                    };
                    unsafe {
                        libc::ioctl(write_file.as_raw_fd(), libc::TIOCSWINSZ as _, &ws);
                    }
                }
            }
        }
    });

    let mut pty_closed = false;

    loop {
        tokio::select! {
            maybe_out = rx_out.recv() => {
                match maybe_out {
                    Some(data) => {
                        if !send_server_msg(&mut socket, &ServerTerminalMsg::Output { data }).await {
                            break;
                        }
                    }
                    None => {
                        pty_closed = true;
                        break;
                    }
                }
            }
            maybe_ws = socket.recv() => {
                match maybe_ws {
                    Some(Ok(Message::Text(txt))) => {
                        if let Ok(parsed) = serde_json::from_str::<ClientTerminalMsg>(&txt) {
                            match parsed {
                                ClientTerminalMsg::Input { data } => {
                                    if tx_in.send(PtyWriteCmd::Input(data)).await.is_err() {
                                        break;
                                    }
                                }
                                ClientTerminalMsg::Resize { cols, rows } => {
                                    let _ = tx_in.send(PtyWriteCmd::Resize { cols, rows }).await;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }

    // Close write handle first so PTY receives EOF/SIGHUP, then kill/reap child cleanly
    drop(tx_in);
    let exit_code = tokio::task::spawn_blocking(move || reap_child(&mut child))
        .await
        .unwrap_or(-1);

    let _ = writer_handle.await;
    let _ = reader_handle.await;

    if pty_closed {
        let _ = send_server_msg(&mut socket, &ServerTerminalMsg::Exit { code: exit_code }).await;
        let _ = socket.send(Message::Close(None)).await;
    }
}
