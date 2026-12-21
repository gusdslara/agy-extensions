//! agy-teclas <programa> [args]: roda o programa num pseudoterminal e troca só uma tecla no caminho:
//! Ctrl+Backspace chega como ^H na maioria dos terminais, que o agy lê como Backspace comum; vira Alt+Backspace.
//! No tmux (onde o atalho do ctrl-backspace resolve) ou sem terminal, só executa o programa, sem ficar no meio.

use std::ffi::{c_char, c_int, c_short, c_ulong, c_void, CStr};
use std::fs::File;
use std::io::{IsTerminal, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{exit, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}
extern "C" {
    fn posix_openpt(flags: c_int) -> c_int;
    fn grantpt(fd: c_int) -> c_int;
    fn unlockpt(fd: c_int) -> c_int;
    fn ptsname(fd: c_int) -> *const c_char;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn setsid() -> c_int;
    fn signal(sig: c_int, handler: usize) -> usize;
    fn raise(sig: c_int) -> c_int;
    fn kill(pid: c_int, sig: c_int) -> c_int;
    fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    #[cfg(target_os = "macos")]
    fn poll(fds: *mut PollFd, n: u32, timeout: c_int) -> c_int;
    #[cfg(not(target_os = "macos"))]
    fn poll(fds: *mut PollFd, n: c_ulong, timeout: c_int) -> c_int;
}
#[cfg(target_os = "macos")]
mod so {
    use super::*;
    pub const TIOCGWINSZ: c_ulong = 0x4008_7468;
    pub const TIOCSWINSZ: c_ulong = 0x8008_7467;
    pub const TIOCSCTTY: c_ulong = 0x2000_7461;
    pub const O_NOCTTY: c_int = 0x20000;
    pub const SIGCONT: c_int = 19;
    pub const SIGSTOP: c_int = 17;
}
#[cfg(not(target_os = "macos"))]
mod so {
    use super::*;
    pub const TIOCGWINSZ: c_ulong = 0x5413;
    pub const TIOCSWINSZ: c_ulong = 0x5414;
    pub const TIOCSCTTY: c_ulong = 0x540e;
    pub const O_NOCTTY: c_int = 0o400;
    pub const SIGCONT: c_int = 18;
    pub const SIGSTOP: c_int = 19;
}
const O_RDWR: c_int = 2;
const POLLIN: c_short = 1;
const WNOHANG: c_int = 1;
const WUNTRACED: c_int = 2;
const SIGHUP: c_int = 1;
const SIGTERM: c_int = 15;
const SIGWINCH: c_int = 28;

static RESIZED: AtomicBool = AtomicBool::new(true);
static ENDING: AtomicBool = AtomicBool::new(false);
extern "C" fn on_signal(sig: c_int) {
    if sig == SIGWINCH { &RESIZED } else { &ENDING }.store(true, Ordering::SeqCst);
}

/// Uma leitura só com ^H é a tecla (repetida, se segurada). No meio de outro texto é conteúdo colado: passa igual.
fn translate(keys: &[u8]) -> Vec<u8> {
    if !keys.is_empty() && keys.iter().all(|b| *b == 0x08) {
        return b"\x1b\x7f".repeat(keys.len());
    }
    keys.to_vec()
}

fn stty(args: &[&str]) -> Option<String> {
    let o = Command::new("stty").args(args).stdin(Stdio::inherit()).stderr(Stdio::null()).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}
fn copy_size(master: RawFd) {
    let mut ws = [0u16; 4];
    unsafe {
        if ioctl(0, so::TIOCGWINSZ, ws.as_mut_ptr()) == 0 {
            ioctl(master, so::TIOCSWINSZ, ws.as_ptr());
        }
    }
}
/// (lado de cá, lado do programa)
fn open_pty() -> Option<(File, File)> {
    unsafe {
        let m = posix_openpt(O_RDWR | so::O_NOCTTY);
        if m < 0 {
            return None;
        }
        let master = File::from_raw_fd(m); // fechado ao sair daqui
        if grantpt(m) != 0 || unlockpt(m) != 0 {
            return None;
        }
        let name = ptsname(m);
        if name.is_null() {
            return None;
        }
        let path = CStr::from_ptr(name).to_str().ok()?.to_string();
        use std::os::unix::fs::OpenOptionsExt;
        let slave = File::options().read(true).write(true).custom_flags(so::O_NOCTTY).open(path).ok()?;
        Some((master.try_clone().ok()?, slave)) // a cópia não passa para o programa (close-on-exec)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(program) = args.first() else {
        eprintln!("uso: agy-teclas <programa> [args]");
        exit(2);
    };
    let mut cmd = Command::new(program);
    cmd.args(&args[1..]);

    let direct = std::env::var_os("TMUX").is_some() || !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal();
    let ready = if direct { None } else { open_pty().and_then(|p| Some((p, stty(&["-g"])?))) };
    let Some(((mut master, slave), saved)) = ready else {
        eprintln!("agy-teclas: {}: {}", program, cmd.exec());
        exit(127);
    };
    copy_size(master.as_raw_fd());
    let io = |f: &File| Stdio::from(f.try_clone().expect("pty"));
    cmd.stdin(io(&slave)).stdout(io(&slave)).stderr(io(&slave));
    unsafe {
        cmd.pre_exec(|| {
            if setsid() < 0 || ioctl(0, so::TIOCSCTTY, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
        let h = on_signal as extern "C" fn(c_int) as *const c_void as usize;
        for s in [SIGHUP, SIGTERM, SIGWINCH] {
            signal(s, h);
        }
    }
    let child = match cmd.spawn() {
        Ok(c) => c.id() as c_int,
        Err(e) => {
            eprintln!("agy-teclas: {}: {}", program, e);
            exit(127);
        }
    };
    drop(cmd);
    drop(slave);
    stty(&["raw", "-echo"]);

    let (mut out, mut inp) = (std::io::stdout(), unsafe { std::mem::ManuallyDrop::new(File::from_raw_fd(0)) });
    let mut buf = [0u8; 65536];
    let mut code = None;
    loop {
        if ENDING.load(Ordering::SeqCst) {
            unsafe { kill(child, SIGHUP) };
            break;
        }
        if RESIZED.swap(false, Ordering::SeqCst) {
            copy_size(master.as_raw_fd());
        }
        let mut fds = [
            PollFd { fd: master.as_raw_fd(), events: POLLIN, revents: 0 },
            PollFd { fd: 0, events: POLLIN, revents: 0 },
        ];
        let n = unsafe { poll(fds.as_mut_ptr(), 2, 500) };
        if n > 0 && fds[0].revents != 0 {
            match master.read(&mut buf) {
                Ok(n) if n > 0 => {
                    if out.write_all(&buf[..n]).and_then(|_| out.flush()).is_err() {
                        break;
                    }
                }
                _ => break, // o programa terminou
            }
        }
        if n > 0 && fds[1].revents != 0 {
            match inp.read(&mut buf) {
                Ok(n) if n > 0 => {
                    if master.write_all(&translate(&buf[..n])).is_err() {
                        break;
                    }
                }
                _ => break, // o terminal fechou
            }
        }
        let mut st = 0;
        if unsafe { waitpid(child, &mut st, WNOHANG | WUNTRACED) } == child {
            if st & 0xff == 0x7f {
                // Ctrl+Z: devolve o terminal ao shell e continua os dois juntos no fg
                stty(&[&saved]);
                unsafe { raise(so::SIGSTOP) };
                stty(&["raw", "-echo"]);
                RESIZED.store(true, Ordering::SeqCst);
                unsafe { kill(child, so::SIGCONT) };
            } else {
                code = Some(st);
                break;
            }
        }
    }
    // o que o programa escreveu ao sair
    let mut last = [PollFd { fd: master.as_raw_fd(), events: POLLIN, revents: 0 }];
    while code.is_some() && unsafe { poll(last.as_mut_ptr(), 1, 0) } > 0 {
        match master.read(&mut buf) {
            Ok(n) if n > 0 => {
                let _ = out.write_all(&buf[..n]).and_then(|_| out.flush());
            }
            _ => break,
        }
    }
    drop(master);
    let st = code.unwrap_or_else(|| {
        let mut st = 0;
        unsafe { waitpid(child, &mut st, 0) };
        st
    });
    stty(&[&saved]);
    exit(if st & 0x7f == 0 { st >> 8 & 0xff } else { 128 + (st & 0x7f) });
}

#[cfg(test)]
mod tests {
    use super::translate;
    #[test]
    fn only_the_lone_key_changes() {
        assert_eq!(translate(b"\x08"), b"\x1b\x7f");
        assert_eq!(translate(b"\x08\x08"), b"\x1b\x7f\x1b\x7f");
        assert_eq!(translate(b"\x7f"), b"\x7f");
        assert_eq!(translate(b"a\x08b"), b"a\x08b");
        assert_eq!(translate(b"\x1b[3;5~"), b"\x1b[3;5~");
        assert_eq!(translate(b""), b"");
    }
}
