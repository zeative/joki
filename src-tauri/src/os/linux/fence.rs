//! The fence around shell commands. It needs neither a password nor a namespace of its own, which some
//! distributions do not give to ordinary programs any more.
//!
//! Two parts of the kernel do the work. Landlock says which files may be written and read. A filter on
//! the system calls hands a few of them to Joki, which carries them out itself or refuses:
//!
//! - Making, renaming and deleting something directly in the home folder. Landlock can only allow that
//!   for everything below a folder, so also for the hidden ones. A new file or folder is therefore one
//!   that was made beforehand, with its own permission, and gets its real name now.
//! - Connections, which must stay on this computer unless the user was asked.
//!
//! The commands run in this order: Joki starts itself again with `--fence`. That process splits off a
//! watcher, and the watcher splits off the shell and answers its system calls. When Joki ends the first
//! one, the watcher ends everything else.

use super::about::home;
use std::ffi::{c_void, CStr, CString, OsStr, OsString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

pub const FLAG: &str = "--fence";

/// Never read: keys, passwords, and the sessions of browsers.
const SECRET: &[&str] = &[
    ".aws",
    ".azure",
    ".config/BraveSoftware",
    ".config/chromium",
    ".config/gcloud",
    ".config/google-chrome",
    ".config/id.zeative.joki",
    ".config/microsoft-edge",
    ".config/mozilla",
    ".config/opera",
    ".config/vivaldi",
    ".docker/config.json",
    ".git-credentials",
    ".gnupg",
    ".kube",
    ".local/share/id.zeative.joki",
    ".local/share/keyrings",
    ".local/share/kwalletd",
    ".mozilla",
    ".netrc",
    ".password-store",
    ".ssh",
    ".thunderbird",
    ".var/app",
    "snap",
];

/// The places where tools that build programs keep their own notes.
const TOOLS: &[&str] = &[
    ".bun/install/cache",
    ".cache",
    ".cargo/git",
    ".cargo/registry",
    ".config/configstore",
    ".config/matplotlib",
    ".gradle",
    ".ipython",
    ".local/state",
    ".m2",
    ".npm",
    ".yarn",
];

/// How many new things one command may make directly in the home folder.
const SPARE: usize = 24;

/// What the kernel of this computer can do, as Landlock counts it. 0 if it has none.
pub fn landlock() -> i64 {
    const VERSION: u32 = 1;
    // SAFETY: only asks for the version.
    let v = unsafe { libc::syscall(444, std::ptr::null::<c_void>(), 0usize, VERSION) };
    v.max(0)
}

type Result<T> = io::Result<T>;

fn check(r: i64) -> Result<i64> {
    match r {
        r if r < 0 => Err(io::Error::last_os_error()),
        r => Ok(r),
    }
}

fn text(path: impl AsRef<OsStr>) -> Result<CString> {
    CString::new(path.as_ref().as_bytes()).map_err(|_| io::ErrorKind::InvalidInput.into())
}

fn code(e: &io::Error) -> i32 {
    e.raw_os_error().unwrap_or(libc::EACCES)
}

fn open_path(path: &Path) -> Result<OwnedFd> {
    let p = text(path)?;
    // SAFETY: the text ends with a zero, and the number is owned from here on.
    unsafe {
        let fd = check(libc::open(p.as_ptr(), libc::O_PATH | libc::O_CLOEXEC).into())?;
        Ok(OwnedFd::from_raw_fd(fd as RawFd))
    }
}

/// The files.
mod land {
    use super::*;

    const WRITE_FILE: u64 = 1 << 1;
    const READ_FILE: u64 = 1 << 2;
    const TRUNCATE: u64 = 1 << 14;
    /// Everything from removing a folder to making a link.
    const CHANGE: u64 = 0x1ff0;
    /// Moving from one folder to another.
    const REFER: u64 = 1 << 13;

    pub struct Rules {
        fd: OwnedFd,
        handled: u64,
    }

    impl Rules {
        /// `alone`: it may not send signals to other apps, nor reach them.
        pub fn new(alone: bool) -> Result<Self> {
            let version = landlock();
            let mut handled = WRITE_FILE | READ_FILE | CHANGE;
            if version >= 2 {
                handled |= REFER;
            }
            if version >= 3 {
                handled |= TRUNCATE;
            }
            let scoped = if version >= 6 && alone { 3 } else { 0u64 };
            let want = [handled, 0, scoped];
            let size = if version >= 6 { 24usize } else { 8 };
            // SAFETY: the kernel reads that many bytes from the list.
            unsafe {
                let fd = check(libc::syscall(444, want.as_ptr(), size, 0u32))?;
                let fd = OwnedFd::from_raw_fd(fd as RawFd);
                Ok(Self { fd, handled })
            }
        }

        fn add(&self, path: &Path, rights: u64) -> Result<()> {
            #[repr(C, packed)]
            struct Rule {
                rights: u64,
                parent: i32,
            }
            let parent = open_path(path)?;
            let folder = std::fs::metadata(path)?.is_dir();
            let mut rights = rights & self.handled;
            if !folder {
                rights &= WRITE_FILE | READ_FILE | TRUNCATE;
            }
            let rule = Rule {
                rights,
                parent: parent.as_raw_fd(),
            };
            // SAFETY: the kernel only reads the rule.
            let r = unsafe { libc::syscall(445, self.fd.as_raw_fd(), 1u32, &rule, 0u32) };
            check(r).map(drop)
        }

        /// What is not there cannot be allowed, and need not be.
        pub fn write(&self, path: &Path) {
            let _ = self.add(path, self.handled);
        }

        /// Everything below that folder may be read, except for these.
        pub fn read(&self, folder: &Path, secret: &[PathBuf]) {
            if !secret.iter().any(|s| s.starts_with(folder)) {
                let _ = self.add(folder, READ_FILE);
                return;
            }
            let inside = std::fs::read_dir(folder).into_iter().flatten().flatten();
            for path in inside.map(|e| e.path()) {
                // What a link leads to is met where it really is, and may be one of the secrets.
                if !secret.contains(&path) && !path.is_symlink() {
                    self.read(&path, secret);
                }
            }
        }

        /// From now on, for this process and everything it starts.
        pub fn enforce(&self) -> Result<()> {
            // SAFETY: only changes what this process may do.
            unsafe { check(libc::syscall(446, self.fd.as_raw_fd(), 0u32)).map(drop) }
        }
    }
}

/// The system calls.
mod calls {
    use super::*;
    use libc::{sock_filter, sock_fprog};

    const ALLOW: u32 = 0x7fff_0000;
    const ASK: u32 = 0x7fc0_0000;
    const NO: u32 = 0x0005_0000;
    #[cfg(target_arch = "x86_64")]
    const HERE: u32 = 0xc000_003e;
    #[cfg(target_arch = "aarch64")]
    const HERE: u32 = 0xc000_00b7;

    fn load(at: u32) -> sock_filter {
        sock_filter {
            code: 0x20,
            jt: 0,
            jf: 0,
            k: at,
        }
    }
    /// Skips so many.
    fn over(many: u32) -> sock_filter {
        sock_filter {
            code: 0x05,
            jt: 0,
            jf: 0,
            k: many,
        }
    }
    /// Goes on if it is equal, and skips so many otherwise.
    fn same(k: u32, skip: usize) -> sock_filter {
        sock_filter {
            code: 0x15,
            jt: 0,
            jf: skip as u8,
            k,
        }
    }
    fn and(k: u32) -> sock_filter {
        sock_filter {
            code: 0x54,
            jt: 0,
            jf: 0,
            k,
        }
    }
    fn end(k: u32) -> sock_filter {
        sock_filter {
            code: 0x06,
            jt: 0,
            jf: 0,
            k,
        }
    }
    /// Where the lower half of an argument is.
    fn arg(n: u32) -> u32 {
        16 + 8 * n
    }

    /// Every call that the watcher looks at.
    fn asked(online: bool, others: bool) -> Vec<i64> {
        let mut all = vec![
            libc::SYS_mkdirat,
            libc::SYS_unlinkat,
            libc::SYS_renameat2,
            libc::SYS_symlinkat,
            libc::SYS_linkat,
            libc::SYS_fchmodat,
            libc::SYS_fchownat,
            libc::SYS_truncate,
        ];
        #[cfg(target_arch = "aarch64")]
        all.push(libc::SYS_renameat);
        #[cfg(target_arch = "x86_64")]
        all.extend([
            libc::SYS_mkdir,
            libc::SYS_unlink,
            libc::SYS_rmdir,
            libc::SYS_rename,
            libc::SYS_renameat,
            libc::SYS_symlink,
            libc::SYS_link,
            libc::SYS_chmod,
            libc::SYS_chown,
            libc::SYS_lchown,
            libc::SYS_creat,
        ]);
        if !online || !others {
            all.push(libc::SYS_connect);
        }
        all
    }

    /// Puts the filter in place for this process. The watcher listens at the other end of what comes
    /// back.
    pub fn filter(online: bool, others: bool) -> Result<OwnedFd> {
        let refuse = |e: i32| end(NO | e as u32);
        // Programs for another kind of processor count their calls differently.
        let mut all = vec![load(4), same(HERE, 1), over(1), refuse(libc::ENOSYS)];
        let mut on = |call: i64, then: Vec<sock_filter>| {
            all.push(load(0));
            all.push(same(call as u32, then.len()));
            all.extend(then);
        };
        // These do the work of others without being seen here, and programs know another way.
        for call in [
            libc::SYS_io_uring_setup,
            libc::SYS_openat2,
            libc::SYS_fchmodat2,
        ] {
            on(call, vec![refuse(libc::ENOSYS)]);
        }
        let makes = |flags: u32| {
            vec![
                load(arg(flags)),
                and(libc::O_CREAT as u32),
                same(0, 1),
                end(ALLOW),
                end(ASK),
            ]
        };
        on(libc::SYS_openat, makes(2));
        #[cfg(target_arch = "x86_64")]
        on(libc::SYS_open, makes(1));
        if !online {
            // Only streams can be watched, so everything else that leads outside stays shut.
            on(
                libc::SYS_socket,
                vec![
                    load(arg(0)),
                    same(libc::AF_UNIX as u32, 1),
                    end(ALLOW),
                    same(libc::AF_NETLINK as u32, 1),
                    end(ALLOW),
                    load(arg(1)),
                    and(0xf),
                    same(libc::SOCK_STREAM as u32, 1),
                    end(ALLOW),
                    refuse(libc::EPERM),
                ],
            );
        }
        for call in asked(online, others) {
            on(call, vec![end(ASK)]);
        }
        all.push(end(ALLOW));
        let program = sock_fprog {
            len: all.len() as u16,
            filter: all.as_mut_ptr(),
        };
        const SET_FILTER: u32 = 1;
        const NEW_LISTENER: u32 = 1 << 3;
        // SAFETY: the kernel copies the program.
        unsafe {
            check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;
            let fd = libc::syscall(libc::SYS_seccomp, SET_FILTER, NEW_LISTENER, &program);
            Ok(OwnedFd::from_raw_fd(check(fd)? as RawFd))
        }
    }
}

/// What happens in the process that the shell runs in, until it becomes the shell.
fn become_shell(rules: &land::Rules, line: &OsStr, news: RawFd, how: (bool, bool)) -> Result<()> {
    // SAFETY: plain calls about this process.
    unsafe {
        libc::setpgid(0, 0);
        let mut none = std::mem::zeroed();
        libc::sigemptyset(&mut none);
        libc::sigprocmask(libc::SIG_SETMASK, &none, std::ptr::null_mut());
    }
    let listener = {
        // Landlock asks for this too.
        // SAFETY: plain call about this process.
        check(unsafe { libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) }.into())?;
        rules.enforce()?;
        calls::filter(how.0, how.1)?
    };
    send_fd(news, listener.as_raw_fd())?;
    drop(listener);
    let args = [c"bash", c"-l", c"-c"].map(CStr::to_owned);
    let line = text(line)?;
    let args: Vec<*const libc::c_char> = args
        .iter()
        .chain([&line])
        .map(|a| a.as_ptr())
        .chain([std::ptr::null()])
        .collect();
    let vars: Vec<CString> = joki_core::for_others(std::env::vars_os().collect())
        .into_iter()
        .filter_map(|(k, v)| text([k.as_bytes(), b"=", v.as_bytes()].concat().to_os()).ok())
        .collect();
    let vars: Vec<*const libc::c_char> = vars
        .iter()
        .map(|v| v.as_ptr())
        .chain([std::ptr::null()])
        .collect();
    // SAFETY: both lists end with a null, and everything in them outlives the call.
    unsafe { libc::execve(c"/bin/bash".as_ptr(), args.as_ptr(), vars.as_ptr()) };
    Err(io::Error::last_os_error())
}

trait ToOs {
    fn to_os(self) -> OsString;
}

impl ToOs for Vec<u8> {
    fn to_os(self) -> OsString {
        OsString::from_vec(self)
    }
}

/// Room for one number of a file in a message.
const ROOM: usize = 64;

fn message(io: &mut libc::iovec, room: &mut [u8; ROOM]) -> libc::msghdr {
    // SAFETY: all zeroes is an empty message.
    let mut m: libc::msghdr = unsafe { std::mem::zeroed() };
    m.msg_iov = io;
    m.msg_iovlen = 1;
    m.msg_control = room.as_mut_ptr().cast();
    // SAFETY: only counts.
    m.msg_controllen = unsafe { libc::CMSG_SPACE(4) } as _;
    m
}

fn send_fd(to: RawFd, fd: RawFd) -> Result<()> {
    let mut byte = [1u8];
    let mut io = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut room = [0u8; ROOM];
    let m = message(&mut io, &mut room);
    // SAFETY: the message has room for exactly this.
    unsafe {
        let c = libc::CMSG_FIRSTHDR(&m);
        (*c).cmsg_level = libc::SOL_SOCKET;
        (*c).cmsg_type = libc::SCM_RIGHTS;
        (*c).cmsg_len = libc::CMSG_LEN(4) as _;
        libc::CMSG_DATA(c).cast::<RawFd>().write_unaligned(fd);
        check(libc::sendmsg(to, &m, 0) as i64).map(drop)
    }
}

fn receive_fd(from: RawFd) -> Result<OwnedFd> {
    let mut byte = [0u8];
    let mut io = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    let mut room = [0u8; ROOM];
    let mut m = message(&mut io, &mut room);
    // SAFETY: the kernel fills in the message, and only what it says is there is read.
    unsafe {
        check(libc::recvmsg(from, &mut m, libc::MSG_CMSG_CLOEXEC) as i64)?;
        let c = libc::CMSG_FIRSTHDR(&m);
        if c.is_null() || (*c).cmsg_type != libc::SCM_RIGHTS {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let fd = libc::CMSG_DATA(c).cast::<RawFd>().read_unaligned();
        Ok(OwnedFd::from_raw_fd(fd))
    }
}

/// Where files may be written.
struct Areas {
    home: PathBuf,
    all: Vec<PathBuf>,
    online: bool,
    others: bool,
}

fn is_hidden(name: &OsStr) -> bool {
    name.as_bytes().starts_with(b".") || name == "snap"
}

impl Areas {
    fn new(folder: &Path, (online, others): (bool, bool)) -> Self {
        let home = home().canonicalize().unwrap_or_else(|_| home());
        let mut all = vec![folder.to_path_buf(), "/tmp".into(), "/var/tmp".into()];
        all.push("/dev".into());
        all.extend(TOOLS.iter().map(|t| home.join(t)));
        let inside = std::fs::read_dir(&home).into_iter().flatten().flatten();
        for e in inside.filter(|e| !is_hidden(&e.file_name())) {
            // A link can lead to one of the hidden folders.
            let real = e.path().canonicalize().unwrap_or_else(|_| e.path());
            let below = real.strip_prefix(&home).ok();
            let below = below.and_then(|p| p.components().next());
            if !below.is_some_and(|c| is_hidden(c.as_os_str())) {
                all.push(real);
            }
        }
        Self {
            home,
            all,
            online,
            others,
        }
    }

    fn holds(&self, path: &Path) -> bool {
        // What the command made itself a moment ago is not in the list.
        let below = path.strip_prefix(&self.home).ok();
        let own = below.and_then(|p| p.components().next());
        self.all.iter().any(|a| path.starts_with(a))
            || own.is_some_and(|c| !is_hidden(c.as_os_str()))
    }

    /// The name of something directly in the home folder that may be changed.
    fn own<'a>(&self, path: &'a Path) -> Option<&'a OsStr> {
        let name = path.file_name()?;
        (path.parent()? == self.home && !is_hidden(name)).then_some(name)
    }
}

/// Empty files and folders that were made beforehand, each with its own permission. That stays with
/// them when they get another name.
struct Spare {
    folder: PathBuf,
}

impl Spare {
    fn shelf() -> PathBuf {
        home().join(".cache/joki-fence")
    }

    fn new(rules: &land::Rules) -> Result<Self> {
        // From commands that were cut off.
        for old in std::fs::read_dir(Self::shelf())
            .into_iter()
            .flatten()
            .flatten()
        {
            let pid = old.file_name().to_string_lossy().parse().unwrap_or(0);
            if !super::apps::is_alive(pid) {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
        let folder = Self::shelf().join(std::process::id().to_string());
        std::fs::create_dir_all(&folder)?;
        for i in 0..SPARE {
            let (f, d) = (folder.join(format!("f{i}")), folder.join(format!("d{i}")));
            std::fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&f)?;
            std::fs::create_dir_all(&d)?;
            rules.write(&f);
            rules.write(&d);
        }
        Ok(Self { folder })
    }

    /// Gives the next one that is left this name. Fails if that is taken.
    fn give(&self, kind: char, to: &Path, mode: u32) -> Result<()> {
        for i in 0..SPARE {
            let from = self.folder.join(format!("{kind}{i}"));
            if !from.exists() {
                continue;
            }
            std::fs::set_permissions(&from, std::fs::Permissions::from_mode(mode))?;
            let (from, to) = (text(&from)?, text(to)?);
            // SAFETY: both texts end with a zero.
            let r = unsafe {
                libc::syscall(
                    libc::SYS_renameat2,
                    libc::AT_FDCWD,
                    from.as_ptr(),
                    libc::AT_FDCWD,
                    to.as_ptr(),
                    libc::RENAME_NOREPLACE,
                )
            };
            return check(r).map(drop);
        }
        Err(io::Error::from_raw_os_error(libc::EDQUOT))
    }
}

impl Drop for Spare {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// How the watcher answers a call.
enum Answer {
    /// The kernel goes on with it, and the files stay guarded by Landlock.
    GoOn,
    Done(i64),
    /// The number of an open file, for the program that asked.
    File(OwnedFd, bool),
}

/// One system call that waits for an answer.
struct Call {
    id: u64,
    pid: u32,
    nr: i64,
    args: [u64; 6],
}

impl Call {
    fn bytes(&self, at: u64, most: usize) -> Result<Vec<u8>> {
        use std::os::unix::fs::FileExt;
        let memory = std::fs::File::open(format!("/proc/{}/mem", self.pid))?;
        let mut all = vec![];
        // Never beyond the end of a page, because the next one may not be there.
        while all.len() < most {
            let from = at + all.len() as u64;
            let page = 4096 - (from % 4096) as usize;
            let mut part = vec![0; page.min(most - all.len())];
            match memory.read_exact_at(&mut part, from) {
                Ok(()) => all.extend(part),
                Err(e) if all.is_empty() => return Err(e),
                Err(_) => break,
            }
            if all.contains(&0) {
                break;
            }
        }
        Ok(all)
    }

    /// The path in an argument, with its folder made real. The last part stays as it is, because it
    /// may be a link that is meant itself.
    fn path(&self, folder: Option<usize>, at: usize) -> Result<PathBuf> {
        let mut said = self.bytes(self.args[at], libc::PATH_MAX as usize)?;
        let end = said.iter().position(|b| *b == 0);
        said.truncate(end.ok_or(io::ErrorKind::InvalidInput)?);
        let said = PathBuf::from(said.to_os());
        let base = match folder.map(|f| self.args[f] as i32) {
            _ if said.is_absolute() => PathBuf::new(),
            None | Some(libc::AT_FDCWD) => std::fs::read_link(format!("/proc/{}/cwd", self.pid))?,
            Some(fd) => std::fs::read_link(format!("/proc/{}/fd/{fd}", self.pid))?,
        };
        let mut whole = base.join(said);
        // `folder/` and `folder/.` mean the folder itself.
        while matches!(whole.components().next_back(), Some(Component::CurDir)) {
            whole.pop();
        }
        match (whole.parent(), whole.file_name()) {
            (Some(parent), Some(name)) => Ok(parent.canonicalize()?.join(name)),
            _ => whole.canonicalize(),
        }
    }

    fn status(&self, what: &str) -> Option<String> {
        let all = std::fs::read_to_string(format!("/proc/{}/status", self.pid)).ok()?;
        let line = all.lines().find_map(|l| l.strip_prefix(what))?;
        Some(line.trim_start_matches(':').trim().to_string())
    }

    fn mode(&self, asked: u64) -> u32 {
        let mask = self.status("Umask");
        let mask = mask.and_then(|m| u32::from_str_radix(&m, 8).ok());
        asked as u32 & 0o777 & !mask.unwrap_or(0o022)
    }

    /// Where each call has its folder and its path, and what it does.
    fn answer(&self, areas: &Areas, spare: &Spare) -> Result<Answer> {
        let a = &self.args;
        match self.nr {
            libc::SYS_openat => self.open(self.path(Some(0), 1)?, a[2], a[3], areas, spare),
            libc::SYS_mkdirat => self.mkdir(&self.path(Some(0), 1)?, a[2], areas, spare),
            libc::SYS_unlinkat => remove(&self.path(Some(0), 1)?, a[2] as i32, areas),
            libc::SYS_renameat2 => self.rename((Some(0), 1), (Some(2), 3), a[4] as u32, areas),
            libc::SYS_renameat => self.rename((Some(0), 1), (Some(2), 3), 0, areas),
            libc::SYS_symlinkat => self.link(&self.path(Some(1), 2)?, areas),
            // A second name for a file would be a way around everything else.
            libc::SYS_linkat => self.second_name(&self.path(Some(0), 1)?, areas),
            libc::SYS_fchmodat | libc::SYS_fchownat => about(&self.path(Some(0), 1)?, areas),
            libc::SYS_truncate => about(&self.path(None, 0)?, areas),
            libc::SYS_connect => self.connect(areas),
            #[cfg(target_arch = "x86_64")]
            nr => match nr {
                libc::SYS_open => self.open(self.path(None, 0)?, a[1], a[2], areas, spare),
                libc::SYS_creat => {
                    let flags = libc::O_CREAT | libc::O_WRONLY | libc::O_TRUNC;
                    self.open(self.path(None, 0)?, flags as u64, a[1], areas, spare)
                }
                libc::SYS_mkdir => self.mkdir(&self.path(None, 0)?, a[1], areas, spare),
                libc::SYS_unlink => remove(&self.path(None, 0)?, 0, areas),
                libc::SYS_rmdir => remove(&self.path(None, 0)?, libc::AT_REMOVEDIR, areas),
                libc::SYS_rename => self.rename((None, 0), (None, 1), 0, areas),
                libc::SYS_symlink => self.link(&self.path(None, 1)?, areas),
                libc::SYS_link => self.second_name(&self.path(None, 0)?, areas),
                libc::SYS_chmod | libc::SYS_chown | libc::SYS_lchown => {
                    about(&self.path(None, 0)?, areas)
                }
                _ => Ok(Answer::GoOn),
            },
            #[cfg(not(target_arch = "x86_64"))]
            _ => Ok(Answer::GoOn),
        }
    }

    fn open(
        &self,
        path: PathBuf,
        flags: u64,
        mode: u64,
        areas: &Areas,
        spare: &Spare,
    ) -> Result<Answer> {
        if areas.own(&path).is_none() || path.symlink_metadata().is_ok() {
            return Ok(Answer::GoOn);
        }
        spare.give('f', &path, self.mode(mode))?;
        let flags = flags as i32;
        let keep = !(libc::O_CREAT | libc::O_EXCL | libc::O_TRUNC);
        let name = text(&path)?;
        // SAFETY: the text ends with a zero, and the number is owned from here on.
        let file = unsafe {
            let fd = libc::open(
                name.as_ptr(),
                flags & keep | libc::O_CLOEXEC | libc::O_NOFOLLOW,
            );
            OwnedFd::from_raw_fd(check(fd.into())? as RawFd)
        };
        Ok(Answer::File(file, flags & libc::O_CLOEXEC != 0))
    }

    fn mkdir(&self, path: &Path, mode: u64, areas: &Areas, spare: &Spare) -> Result<Answer> {
        if areas.own(path).is_none() || path.symlink_metadata().is_ok() {
            return Ok(Answer::GoOn);
        }
        spare.give('d', path, self.mode(mode))?;
        Ok(Answer::Done(0))
    }

    fn link(&self, path: &Path, areas: &Areas) -> Result<Answer> {
        if areas.own(path).is_none() {
            return Ok(Answer::GoOn);
        }
        let mut target = self.bytes(self.args[0], libc::PATH_MAX as usize)?;
        let end = target.iter().position(|b| *b == 0);
        target.truncate(end.ok_or(io::ErrorKind::InvalidInput)?);
        std::os::unix::fs::symlink(target.to_os(), path)?;
        Ok(Answer::Done(0))
    }

    fn second_name(&self, from: &Path, areas: &Areas) -> Result<Answer> {
        match areas.holds(from) {
            true => Ok(Answer::GoOn),
            false => Err(io::Error::from_raw_os_error(libc::EACCES)),
        }
    }

    fn rename(
        &self,
        from: (Option<usize>, usize),
        to: (Option<usize>, usize),
        flags: u32,
        areas: &Areas,
    ) -> Result<Answer> {
        let (from, to) = (self.path(from.0, from.1)?, self.path(to.0, to.1)?);
        if areas.own(&from).is_none() && areas.own(&to).is_none() {
            return Ok(Answer::GoOn);
        }
        let fine = |p: &Path| areas.own(p).is_some() || p.parent().is_some_and(|f| areas.holds(f));
        if !fine(&from) || !fine(&to) {
            return Err(io::Error::from_raw_os_error(libc::EACCES));
        }
        // Through the folders themselves, so nobody can put another one in their place meanwhile.
        let at = |p: &Path| -> Result<(OwnedFd, CString)> {
            let folder = open_path(p.parent().unwrap_or(p))?;
            let real = std::fs::read_link(format!("/proc/self/fd/{}", folder.as_raw_fd()))?;
            if real != areas.home && !areas.holds(&real) {
                return Err(io::Error::from_raw_os_error(libc::EACCES));
            }
            Ok((folder, text(p.file_name().unwrap_or_default())?))
        };
        let (a, b) = (at(&from)?, at(&to)?);
        // SAFETY: both texts end with a zero.
        let r = unsafe {
            libc::syscall(
                libc::SYS_renameat2,
                a.0.as_raw_fd(),
                a.1.as_ptr(),
                b.0.as_raw_fd(),
                b.1.as_ptr(),
                flags,
            )
        };
        check(r).map(Answer::Done)
    }

    /// Joki makes the connection itself, with its own copy of the address, so that the address cannot
    /// change after it was looked at.
    fn connect(&self, areas: &Areas) -> Result<Answer> {
        let no = || Err(io::Error::from_raw_os_error(libc::EPERM));
        let long = (self.args[2] as usize).min(128);
        let mut address = vec![0u8; long];
        use std::os::unix::fs::FileExt;
        let memory = std::fs::File::open(format!("/proc/{}/mem", self.pid))?;
        memory.read_exact_at(&mut address, self.args[1])?;
        if long < 2 {
            return Ok(Answer::GoOn);
        }
        let family = i32::from(u16::from_ne_bytes([address[0], address[1]]));
        // What is allowed whatever the address says needs no closer look.
        match family {
            libc::AF_INET | libc::AF_INET6 if areas.online => return Ok(Answer::GoOn),
            _ => {}
        }
        let fine = match family {
            libc::AF_INET | libc::AF_INET6 => is_here(family, &address),
            libc::AF_UNIX => {
                let path = &address[2..];
                match path.first() {
                    None => true,
                    // A name without a file, which is how desktops reach each other.
                    Some(0) => areas.others,
                    Some(_) => {
                        let end = path.iter().position(|b| *b == 0).unwrap_or(path.len());
                        let path = PathBuf::from(path[..end].to_vec().to_os());
                        let base = std::fs::read_link(format!("/proc/{}/cwd", self.pid))?;
                        areas.meets(&base.join(path))
                    }
                }
            }
            _ => true,
        };
        if !fine {
            return no();
        }
        let own = self.status("Tgid").and_then(|t| t.parse::<i32>().ok());
        let own = own.ok_or(io::ErrorKind::NotFound)?;
        // SAFETY: both numbers are owned from here on.
        let socket = unsafe {
            let process = check(libc::syscall(libc::SYS_pidfd_open, own, 0))?;
            let process = OwnedFd::from_raw_fd(process as RawFd);
            let theirs = self.args[0] as i32;
            let fd = libc::syscall(libc::SYS_pidfd_getfd, process.as_raw_fd(), theirs, 0);
            OwnedFd::from_raw_fd(check(fd)? as RawFd)
        };
        if family == libc::AF_UNIX && address[2..].first().is_some_and(|b| *b != 0 && *b != b'/') {
            // Relative to the folder of the program, which is another one than that of Joki.
            return Ok(Answer::GoOn);
        }
        let r = unsafe { libc::connect(socket.as_raw_fd(), address.as_ptr().cast(), long as u32) };
        check(r.into()).map(Answer::Done)
    }
}

/// An address of this computer itself.
fn is_here(family: i32, address: &[u8]) -> bool {
    match family {
        libc::AF_INET => {
            address.get(4).is_some_and(|b| *b == 127) || address.get(4..8) == Some(&[0; 4])
        }
        _ => {
            let Some(ip) = address
                .get(8..24)
                .and_then(|a| <[u8; 16]>::try_from(a).ok())
            else {
                return false;
            };
            let ip = std::net::Ipv6Addr::from(ip);
            let v4 = ip.to_ipv4_mapped();
            ip.is_loopback() || ip.is_unspecified() || v4.is_some_and(|v| v.is_loopback())
        }
    }
}

impl Areas {
    /// A program that waits at that place may be spoken to. The ones that belong to the desktop are
    /// other apps, and some of the rest have more rights than the user.
    fn meets(&self, socket: &Path) -> bool {
        const OWNER: &[&str] = &["docker", "containerd", "podman", "libvirt", "lxd", "incus"];
        const NAMES: &[&str] = &["systemd/resolve", "nscd", "avahi-daemon"];
        let name = socket.to_string_lossy();
        if OWNER.iter().any(|o| name.contains(o)) {
            return false;
        }
        if NAMES.iter().any(|n| name.contains(n)) {
            return self.online;
        }
        let desktop =
            name.contains(".X11-unix") || name.contains(".ICE-unix") || name.contains("dbus-");
        let real = socket.parent().and_then(|p| p.canonicalize().ok());
        let own = real.is_some_and(|r| self.holds(&r)) && !desktop;
        own || self.others
    }
}

fn remove(path: &Path, flags: i32, areas: &Areas) -> Result<Answer> {
    if areas.own(path).is_none() {
        return Ok(Answer::GoOn);
    }
    let name = text(path)?;
    // SAFETY: the text ends with a zero.
    let r = unsafe { libc::unlinkat(libc::AT_FDCWD, name.as_ptr(), flags) };
    check(r.into()).map(Answer::Done)
}

/// Who owns a file and who may open it, which Landlock does not guard.
fn about(path: &Path, areas: &Areas) -> Result<Answer> {
    let real = path.canonicalize()?;
    match areas.holds(&real) {
        true => Ok(Answer::GoOn),
        false => Err(io::Error::from_raw_os_error(libc::EACCES)),
    }
}

/// The other end of the filter.
struct Watcher {
    listener: OwnedFd,
    areas: Areas,
    spare: Spare,
}

impl Watcher {
    const RECEIVE: u64 = 0xc050_2100;
    const SEND: u64 = 0xc018_2101;
    const VALID: u64 = 0x4008_2102;
    const GIVE: u64 = 0x4018_2103;

    fn ask<T>(&self, what: u64, with: &mut T) -> Result<i64> {
        // SAFETY: every number above belongs to the size of the thing it is called with.
        check(unsafe { libc::ioctl(self.listener.as_raw_fd(), what as _, with) }.into())
    }

    /// Takes one call and answers it. Connections can take a while, so they do not hold up the others.
    fn serve(self: &Arc<Self>) -> Result<()> {
        // The number, the process, flags, the call, the processor, the place, and six arguments.
        let mut raw = [0u64; 10];
        self.ask(Self::RECEIVE, &mut raw)?;
        let args = [raw[4], raw[5], raw[6], raw[7], raw[8], raw[9]];
        let call = Call {
            id: raw[0],
            pid: raw[1] as u32,
            nr: i64::from(raw[2] as u32),
            args,
        };
        let this = self.clone();
        let work = move || this.reply(&call);
        match i64::from(raw[2] as u32) == libc::SYS_connect {
            true => drop(std::thread::spawn(work)),
            false => work(),
        }
        Ok(())
    }

    fn reply(&self, call: &Call) {
        let answer = call.answer(&self.areas, &self.spare);
        // The process may have ended meanwhile, and its number may belong to another one now.
        if self.ask(Self::VALID, &mut call.id.clone()).is_err() {
            return;
        }
        const GO_ON: u64 = 1;
        let (value, error, flags) = match answer {
            Ok(Answer::GoOn) => (0, 0, GO_ON),
            Ok(Answer::Done(n)) => (n, 0, 0),
            Ok(Answer::File(file, close)) => {
                #[repr(C)]
                struct Give {
                    id: u64,
                    flags: u32,
                    from: u32,
                    to: u32,
                    new: u32,
                }
                let mut give = Give {
                    id: call.id,
                    flags: 0,
                    from: file.as_raw_fd() as u32,
                    to: 0,
                    new: if close { libc::O_CLOEXEC as u32 } else { 0 },
                };
                match self.ask(Self::GIVE, &mut give) {
                    Ok(n) => (n, 0, 0),
                    Err(e) => (0, -code(&e), 0),
                }
            }
            // A path that leads nowhere is for the kernel to complain about.
            Err(e) if e.kind() == io::ErrorKind::NotFound => (0, 0, GO_ON),
            Err(e) => (0, -code(&e), 0),
        };
        let mut send = [call.id, value as u64, u64::from(error as u32) | flags << 32];
        let _ = self.ask(Self::SEND, &mut send);
    }
}

/// Everything that this process has started, however it was split off.
fn children() -> Vec<i32> {
    let own = std::process::id();
    let all = std::fs::read_to_string(format!("/proc/{own}/task/{own}/children"));
    let all = all.unwrap_or_default();
    all.split_whitespace()
        .filter_map(|p| p.parse().ok())
        .collect()
}

/// Runs the shell and watches over it. `tell` gets how it ended.
fn watch(line: &OsStr, how: (bool, bool), tell: OwnedFd) -> Result<()> {
    let folder = std::env::current_dir()?;
    let rules = land::Rules::new(!how.1)?;
    let areas = Areas::new(&folder, how);
    let secret: Vec<PathBuf> = SECRET.iter().map(|s| areas.home.join(s)).collect();
    rules.read(Path::new("/"), &secret);
    areas.all.iter().for_each(|a| rules.write(a));
    let spare = Spare::new(&rules)?;
    rules.read(&spare.folder, &[]);

    let mut pair = [0 as RawFd; 2];
    // SAFETY: both numbers are owned below. This process has only one thread, so it may be split.
    let (shell, news) = unsafe {
        let kind = libc::SOCK_STREAM | libc::SOCK_CLOEXEC;
        check(libc::socketpair(libc::AF_UNIX, kind, 0, pair.as_mut_ptr()).into())?;
        libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0);
        let shell = check(libc::fork().into())? as i32;
        if shell == 0 {
            libc::close(tell.as_raw_fd());
            let e = become_shell(&rules, line, pair[1], how);
            eprintln!("the safety fence could not be put up: {e:?}");
            libc::_exit(126);
        }
        (shell, pair.map(|fd| OwnedFd::from_raw_fd(fd)))
    };
    let [ours, theirs] = news;
    drop(theirs);
    let listener = receive_fd(ours.as_raw_fd());
    let watcher = listener.map(|listener| {
        Arc::new(Watcher {
            listener,
            areas,
            spare,
        })
    });
    // Without one, the shell has already said why.
    let watcher = watcher.ok();
    let mut told = false;
    let mut cut = false;
    loop {
        let fd = watcher.as_ref().map_or(-1, |w| w.listener.as_raw_fd());
        let one = |fd: RawFd, events: i16| libc::pollfd {
            fd,
            events,
            revents: 0,
        };
        // The other end is closed when Joki has ended the first process.
        let end = if told { -1 } else { tell.as_raw_fd() };
        let mut wait = [one(fd, libc::POLLIN), one(end, 0)];
        // SAFETY: the list has two entries.
        unsafe { libc::poll(wait.as_mut_ptr(), 2, 25) };
        if wait[0].revents & libc::POLLIN != 0 {
            if let Some(w) = &watcher {
                let _ = w.serve();
            }
        }
        cut |= wait[1].revents & (libc::POLLERR | libc::POLLHUP) != 0;
        if cut {
            for pid in children() {
                // SAFETY: only ends what this process has started.
                unsafe {
                    libc::kill(-pid, libc::SIGKILL);
                    libc::kill(pid, libc::SIGKILL);
                }
            }
        }
        loop {
            let mut status = 0;
            // SAFETY: only asks how a child ended.
            match unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) } {
                0 => break,
                pid if pid < 0 => return Ok(()),
                pid if pid == shell => {
                    let code = match libc::WIFEXITED(status) {
                        true => libc::WEXITSTATUS(status),
                        false => 128 + libc::WTERMSIG(status),
                    };
                    // SAFETY: writes one byte. Commands that go on in the background are still
                    // watched afterwards.
                    unsafe { libc::write(tell.as_raw_fd(), [code as u8].as_ptr().cast(), 1) };
                    told = true;
                }
                _ => {}
            }
        }
    }
}

/// Called first thing when Joki starts. Only comes back if it was not started for this.
pub fn enter() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|a| a != FLAG) {
        return;
    }
    let how = args.next().unwrap_or_default();
    let how = how.to_string_lossy().into_owned();
    let line = args.next().unwrap_or_default();
    let mut ends = [0 as RawFd; 2];
    // SAFETY: Joki has only one thread at this point, so it may be split. The numbers are used by one
    // side each.
    unsafe {
        if libc::socketpair(
            libc::AF_UNIX,
            libc::SOCK_STREAM | libc::SOCK_CLOEXEC,
            0,
            ends.as_mut_ptr(),
        ) < 0
        {
            libc::_exit(126);
        }
        let watcher = libc::fork();
        if watcher == 0 {
            libc::close(ends[0]);
            // Apart from the group of the shell that started this, so only Joki ends it.
            libc::setsid();
            let how = (how.contains("online"), how.contains("others"));
            if let Err(e) = watch(&line, how, OwnedFd::from_raw_fd(ends[1])) {
                eprintln!("the safety fence could not be put up: {e}");
                libc::_exit(126);
            }
            libc::_exit(0);
        }
        libc::close(ends[1]);
        let mut code = [126u8];
        while libc::read(ends[0], code.as_mut_ptr().cast(), 1) < 0 {}
        libc::_exit(code[0].into());
    }
}
