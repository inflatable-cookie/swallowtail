use nix::errno::Errno;
use nix::sys::signal::kill;
use nix::unistd::{Pid, geteuid};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use std::fmt::Write as _;
use std::fs::{self, DirBuilder, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, Read as _};
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use swallowtail_core::ConfiguredInstanceId;
use swallowtail_runtime::{DurableStoreError as Error, DurableStoreIdentity};

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub(super) struct DirectoryIdentity {
    device: u64,
    inode: u64,
}

impl DirectoryIdentity {
    pub(super) fn inspect(path: &Path) -> io::Result<Self> {
        let metadata = path.symlink_metadata()?;
        require_private(&metadata, metadata.is_dir())?;
        Ok(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
        })
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Token([u8; 16]);

impl Token {
    pub(super) fn random() -> Result<Self, Error> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes).map_err(unavailable)?;
        Ok(Self(bytes))
    }

    fn text(self) -> String {
        format!("{:032x}", u128::from_be_bytes(self.0))
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Generation {
    pub(super) token: Token,
    pub(super) directory: DirectoryIdentity,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) enum State {
    Vacant,
    Provisioning(Token),
    Ready(Generation, Custody),
    Deleting(Generation),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) enum Custody {
    Idle,
    Starting,
    Running(i32),
}

impl Custody {
    pub(super) fn verify_idle(self) -> Result<(), Error> {
        match self {
            Self::Idle => Ok(()),
            Self::Running(pid) if pid > 0 => match kill(Pid::from_raw(pid), None) {
                Err(Errno::ESRCH) => Ok(()),
                Ok(()) | Err(Errno::EPERM) => Err(Error::InUse),
                Err(_) => Err(Error::CustodyUnverified),
            },
            Self::Starting | Self::Running(_) => Err(Error::CustodyUnverified),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Record {
    instance_key: String,
    id: Token,
    state: State,
}

pub(super) struct LockedSlot {
    _lock: File,
    path: PathBuf,
    record: Record,
}

impl LockedSlot {
    pub(super) fn lock(
        root: &Path,
        instance: &ConfiguredInstanceId,
        initialize: bool,
    ) -> Result<Self, Error> {
        let mut key = String::with_capacity(64);
        for byte in Sha256::digest(instance.as_str().as_bytes()) {
            write!(key, "{byte:02x}").map_err(unavailable)?;
        }
        let path = root.join(&key);
        if initialize {
            create_private_directory(&path).map_err(unavailable)?;
        } else {
            DirectoryIdentity::inspect(&path).map_err(|error| {
                if error.kind() == io::ErrorKind::NotFound {
                    Error::StaleGeneration
                } else {
                    Error::StorageUnavailable
                }
            })?;
        }
        let lock = OpenOptions::new()
            .create(initialize)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
            .open(path.join("lock"))
            .map_err(unavailable)?;
        let metadata = lock.metadata().map_err(unavailable)?;
        require_private(&metadata, metadata.is_file()).map_err(unavailable)?;
        lock.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => Error::InUse,
            TryLockError::Error(_) => Error::StorageUnavailable,
        })?;

        let record = match read_record(&path.join("record")) {
            Ok(record) if key == record.instance_key => record,
            Err(error) if initialize && error.kind() == io::ErrorKind::NotFound => {
                // Only an untouched slot can bootstrap its stable ID.
                for entry in fs::read_dir(&path).map_err(unavailable)? {
                    let name = entry.map_err(unavailable)?.file_name();
                    if name != "lock" && name != "record.next" {
                        return Err(Error::StorageUnavailable);
                    }
                }
                let record = Record {
                    instance_key: key,
                    id: Token::random()?,
                    state: State::Vacant,
                };
                write_record(&path, &record).map_err(unavailable)?;
                record
            }
            _ => return Err(Error::StorageUnavailable),
        };
        Ok(Self {
            _lock: lock,
            path,
            record,
        })
    }

    pub(super) const fn state(&self) -> State {
        self.record.state
    }

    pub(super) fn set_state(&mut self, state: State) -> Result<(), Error> {
        self.record.state = state;
        write_record(&self.path, &self.record).map_err(unavailable)
    }

    pub(super) fn identity(
        &self,
        instance: ConfiguredInstanceId,
        generation: Generation,
    ) -> Result<DurableStoreIdentity, Error> {
        Ok(DurableStoreIdentity::new(
            instance,
            swallowtail_runtime::DurableStoreId::new(self.record.id.text()).map_err(unavailable)?,
            swallowtail_runtime::DurableStoreGeneration::new(generation.token.text())
                .map_err(unavailable)?,
        ))
    }

    pub(super) fn generation_path(&self, token: Token) -> PathBuf {
        self.path.join(token.text())
    }

    pub(super) fn provision(&mut self, token: Token) -> Result<Generation, Error> {
        let directory =
            create_private_directory(&self.generation_path(token)).map_err(unavailable)?;
        let generation = Generation { token, directory };
        self.set_state(State::Ready(generation, Custody::Idle))?;
        Ok(generation)
    }

    pub(super) fn verify_path(&self, generation: Generation) -> Result<PathBuf, Error> {
        let path = self.generation_path(generation.token);
        if DirectoryIdentity::inspect(&path).map_err(unavailable)? != generation.directory {
            return Err(Error::StorageUnavailable);
        }
        Ok(path)
    }

    pub(super) fn delete_directory(&self, generation: Generation) -> Result<(), Error> {
        let path = self.generation_path(generation.token);
        match DirectoryIdentity::inspect(&path) {
            Ok(directory) if directory == generation.directory => {
                fs::remove_dir_all(path).map_err(unavailable)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            _ => Err(Error::StorageUnavailable),
        }
    }
}

fn create_private_directory(path: &Path) -> io::Result<DirectoryIdentity> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    DirectoryIdentity::inspect(path)
}

fn require_private(metadata: &Metadata, expected_type: bool) -> io::Result<()> {
    if expected_type && metadata.uid() == geteuid().as_raw() && metadata.mode() & 0o077 == 0 {
        Ok(())
    } else {
        Err(io::Error::other(
            "Durable store requires private host-owned storage",
        ))
    }
}

fn read_record(path: &Path) -> io::Result<Record> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(path)?;
    let metadata = file.metadata()?;
    require_private(&metadata, metadata.is_file())?;
    serde_json::from_reader(file.take(4096)).map_err(io::Error::other)
}

fn write_record(path: &Path, record: &Record) -> io::Result<()> {
    let staging = path.join("record.next");
    match fs::remove_file(&staging) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staging)?;
    serde_json::to_writer(file, record).map_err(io::Error::other)?;
    fs::rename(staging, path.join("record"))
}

pub(super) fn unavailable<T>(_error: T) -> Error {
    Error::StorageUnavailable
}
