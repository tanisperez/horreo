//! The places of the side bar: the user's folders and the connected disks.
//!
//! The filtering of the disks comes from Vano's `vano-system`: it moves to telaio when both
//! apps can depend on it there.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The user's standard folders, which the app names in its own language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UserFolder {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
}

/// The standard folders that exist, in the order of the side bar.
pub fn user_folders() -> Vec<(UserFolder, PathBuf)> {
    let home = dirs::home_dir();
    [
        (UserFolder::Home, home.clone()),
        (UserFolder::Desktop, dirs::desktop_dir()),
        (UserFolder::Documents, dirs::document_dir()),
        (UserFolder::Downloads, dirs::download_dir()),
        (UserFolder::Pictures, dirs::picture_dir()),
        (UserFolder::Music, dirs::audio_dir()),
        (UserFolder::Videos, dirs::video_dir()),
    ]
    .into_iter()
    .filter_map(|(folder, path)| Some((folder, path?)))
    // XDG turns off a folder by pointing it at the home folder.
    .filter(|(folder, path)| *folder == UserFolder::Home || Some(path) != home.as_ref())
    .filter(|(_, path)| path.is_dir())
    .collect()
}

/// A connected disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub mount_point: PathBuf,
    /// The volume's own name, when it has one.
    pub label: Option<String>,
    device: String,
    file_system: String,
    /// The disk of the operating system.
    pub system: bool,
    pub removable: bool,
    pub total: u64,
    pub available: u64,
}

/// The connected disks, the system one first. A few milliseconds: call it when the side bar is
/// built or the window gets the focus, never on a timer.
pub fn volumes() -> Vec<Volume> {
    let disks = match sysinfo::Disks::new_with_refreshed_list() {
        Ok(disks) => disks,
        Err(error) => {
            log::warn!("cannot list the disks: {error}");
            return Vec::new();
        }
    };
    let labels = linux_labels();
    let system_drive = std::env::var("SystemDrive").ok();
    let raw = disks
        .iter()
        .map(|disk| {
            let mount_point = disk.mount_point().to_path_buf();
            let device = disk.name().to_string_lossy().into_owned();
            Volume {
                label: match cfg!(target_os = "linux") {
                    true => labels.get(&device).cloned(),
                    false => Some(device.clone()).filter(|name| !name.is_empty()),
                },
                system: match cfg!(windows) {
                    true => system_drive.as_deref().is_some_and(|drive| {
                        let mount = mount_point.to_string_lossy();
                        let mount = mount.trim_end_matches(['\\', '/']);
                        mount.eq_ignore_ascii_case(drive)
                    }),
                    false => mount_point == Path::new("/"),
                },
                device,
                file_system: disk.file_system().to_string_lossy().into_owned(),
                removable: disk.is_removable(),
                total: disk.total_space(),
                available: disk.available_space(),
                mount_point,
            }
        })
        .collect();
    select(raw, cfg!(windows))
}

/// The free space of the disk that holds `path`, `None` when it is not on a known one (a network
/// folder).
pub fn volume_of<'a>(path: &Path, volumes: &'a [Volume]) -> Option<&'a Volume> {
    volumes
        .iter()
        .filter(|volume| path.starts_with(&volume.mount_point))
        .max_by_key(|volume| volume.mount_point.components().count())
}

/// Whether `path` is on a disk of this computer, whose changes the system tells. A network folder
/// also changes from other computers, which nobody tells.
#[cfg(target_os = "linux")]
pub fn is_local(path: &Path, _volumes: &[Volume]) -> bool {
    std::fs::read_to_string("/proc/self/mounts")
        .is_ok_and(|mounts| file_system_of(path, &mounts).is_some_and(tells_changes))
}

#[cfg(not(target_os = "linux"))]
pub fn is_local(path: &Path, volumes: &[Volume]) -> bool {
    volume_of(path, volumes).is_some()
}

/// The file system that holds `path`, from the mounts of Linux. The last one over the same folder
/// is the one seen.
#[cfg(target_os = "linux")]
fn file_system_of<'a>(path: &Path, mounts: &'a str) -> Option<&'a str> {
    mounts
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ').skip(1);
            // The kernel escapes what would break the line.
            let folder = fields.next()?.replace("\\040", " ");
            Some((PathBuf::from(folder), fields.next()?))
        })
        .filter(|(folder, _)| path.starts_with(folder))
        .max_by_key(|(folder, _)| folder.components().count())
        .map(|(_, file_system)| file_system)
}

/// The usual file systems of disks. Any other one is read again when in doubt.
#[cfg(target_os = "linux")]
fn tells_changes(file_system: &str) -> bool {
    matches!(
        file_system,
        "ext2"
            | "ext3"
            | "ext4"
            | "btrfs"
            | "xfs"
            | "f2fs"
            | "zfs"
            | "bcachefs"
            | "tmpfs"
            | "ntfs3"
            | "fuseblk"
            | "vfat"
            | "exfat"
    )
}

/// Keeps what a person calls a disk.
fn select(raw: Vec<Volume>, windows: bool) -> Vec<Volume> {
    let mut kept: Vec<Volume> = raw
        .into_iter()
        .filter(|volume| volume.total > 0)
        .filter(|volume| {
            windows || !(is_pseudo(&volume.file_system) || is_hidden_mount(&volume.mount_point))
        })
        .collect();
    let depth = |volume: &Volume| volume.mount_point.components().count();
    if !windows {
        // The same disk seen twice (btrfs subvolumes, bind mounts): its shortest mount point.
        kept.sort_by_key(depth);
        let mut seen = std::collections::HashSet::new();
        kept.retain(|volume| seen.insert(volume.device.clone()));
    }
    kept.sort_by(|a, b| {
        b.system
            .cmp(&a.system)
            .then(a.removable.cmp(&b.removable))
            .then(a.mount_point.cmp(&b.mount_point))
    });
    kept
}

/// File systems with no files of their own. `fuseblk`, the driver of NTFS disks, is a real one.
fn is_pseudo(file_system: &str) -> bool {
    matches!(
        file_system,
        "overlay" | "ramfs" | "tmpfs" | "efivarfs" | "autofs" | "zram" | "squashfs"
    ) || file_system.starts_with("fuse.")
}

fn is_hidden_mount(mount: &Path) -> bool {
    const HIDDEN: [&str; 6] = [
        "/boot",
        "/efi",
        "/snap",
        "/var/snap",
        "/var/lib/docker",
        "/var/lib/containers",
    ];
    HIDDEN.iter().any(|hidden| mount.starts_with(hidden))
}

/// Device path to volume label, from `/dev/disk/by-label`.
fn linux_labels() -> HashMap<String, String> {
    let Ok(entries) = std::fs::read_dir("/dev/disk/by-label") else {
        return HashMap::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let device = std::fs::canonicalize(entry.path()).ok()?;
            let label = decode_udev(&entry.file_name().to_string_lossy());
            Some((device.to_string_lossy().into_owned(), label))
        })
        .collect()
}

/// Undoes udev's escaping of a label in a link name: `My\x20Disk` is `My Disk`.
fn decode_udev(name: &str) -> String {
    let mut bytes = Vec::with_capacity(name.len());
    let raw = name.as_bytes();
    let mut index = 0;
    while index < raw.len() {
        if raw[index..].starts_with(b"\\x")
            && let Some(hex) = name.get(index + 2..index + 4)
            && let Ok(byte) = u8::from_str_radix(hex, 16)
        {
            bytes.push(byte);
            index += 4;
        } else {
            bytes.push(raw[index]);
            index += 1;
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(all(test, unix))]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn volume(mount: &str, device: &str, file_system: &str, removable: bool) -> Volume {
        Volume {
            mount_point: mount.into(),
            label: None,
            device: device.into(),
            file_system: file_system.into(),
            system: mount == "/",
            removable,
            total: 100,
            available: 40,
        }
    }

    #[test]
    fn only_what_a_person_calls_a_disk_is_kept() {
        let kept = select(
            vec![
                volume("/run/media/ana/KINGSTON", "/dev/sdb1", "exfat", true),
                volume("/home", "/dev/nvme0n1p2", "btrfs", false),
                volume("/", "/dev/nvme0n1p2", "btrfs", false),
                volume("/boot", "/dev/nvme0n1p1", "vfat", false),
                volume(
                    "/run/user/1000/gvfs",
                    "gvfsd-fuse",
                    "fuse.gvfsd-fuse",
                    false,
                ),
                volume("/mnt/data", "/dev/sda1", "fuseblk", false),
            ],
            false,
        );
        let mounts: Vec<_> = kept
            .iter()
            .map(|volume| volume.mount_point.to_str())
            .collect();
        assert_eq!(
            mounts,
            [
                Some("/"),
                Some("/mnt/data"),
                Some("/run/media/ana/KINGSTON")
            ]
        );
        let inside = Path::new("/run/media/ana/KINGSTON/x");
        assert_eq!(volume_of(inside, &kept), kept.last());
    }

    #[test]
    fn a_label_loses_the_escapes_of_udev() {
        assert_eq!(decode_udev("My\\x20Disk"), "My Disk");
        assert_eq!(decode_udev("m\\xc3\\xbasica"), "música");
        assert_eq!(decode_udev("odd\\x"), "odd\\x");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn network_folders_are_not_local() {
        let mounts = "/dev/sda1 / ext4 rw 0 0\n\
                      nas:/data /mnt/my\\040nas nfs4 rw 0 0\n\
                      gvfsd-fuse /run/user/1000/gvfs fuse.gvfsd-fuse rw 0 0\n\
                      tmpfs /tmp tmpfs rw 0 0\n";
        let local = |path: &str| file_system_of(Path::new(path), mounts).is_some_and(tells_changes);
        assert!(local("/home/ana"));
        assert!(local("/tmp/x"));
        assert!(!local("/mnt/my nas/photos"));
        assert!(!local(
            "/run/user/1000/gvfs/smb-share:server=nas,share=photos"
        ));
    }
}
