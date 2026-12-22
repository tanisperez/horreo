//! Taking out a removable disk.

use std::io;
use std::path::Path;
use std::process::Command;

/// Ejects the disk mounted at `mount_point`. Blocking: it waits for what is left to write.
pub fn eject(mount_point: &Path) -> io::Result<()> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt as _;
        /// `CREATE_NO_WINDOW`.
        const NO_WINDOW: u32 = 0x0800_0000;
        let letter = mount_point.to_string_lossy();
        let mut command = Command::new("powershell");
        command
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$shell = New-Object -ComObject Shell.Application; \
                 $shell.Namespace(17).ParseName($env:HORREO_DISK).InvokeVerb('Eject'); \
                 Start-Sleep -Seconds 2",
            ])
            .env("HORREO_DISK", letter.trim_end_matches('\\'))
            .creation_flags(NO_WINDOW);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = Command::new("gio");
        command.args(["mount", "--eject"]).arg(mount_point);
        command
    };
    let output = command.output();
    // Without GVfs, or for a disk it does not know.
    #[cfg(not(windows))]
    let output = match output {
        Ok(output) if output.status.success() => Ok(output),
        _ => Command::new("umount").arg(mount_point).output(),
    };
    let output = output?;
    match output.status.success() {
        true => Ok(()),
        false => Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
        )),
    }
}
