# Architecture

Hórreo is a Cargo workspace. Only `horreo-app` knows about windows: the other crates have no gpui
and are tested without one.

```
horreo-app      window, views and state
 ├─ horreo-cli      command line: --help, --version, --file-manager
 │   └─ horreo-desktop
 ├─ horreo-desktop  Win+E and Meta+E, folders by default, open with, terminals, Fardo, clipboard, eject,
 │                  choosing files for other programs
 ├─ horreo-net      shared folders and SSH: GVfs on Linux, UNC paths and WSL on Windows
 ├─ horreo-fs       list, watch, search, copy, move, trash, compress
 └─ horreo-core     entries, sorting, names, addresses, history (no IO)
```

`telaio-ui` gives the design system and the common components, `telaio-app` the application shell
(language, logs, window, updater glue) and `telaio-update` the updater.

## The window

`AppView` (`views/root.rs`) holds the state of the window. Every other module of `views/` adds one
part of it: the title bar, the side bar, each view, each dialog. The state without views lives in
`state/` and is unit tested.

A tab (`state/tab.rs`) shows a `Place`: a folder, the trash or a server with its shared folders. The
selection keeps paths, not positions, so it survives sorting and a folder that changes.

## Reading a folder

1. The user opens `~/Documents`. The tab changes its place and the view asks for the listing on a
   background thread.
2. The result goes to `Tab::set_entries`, which filters and sorts it once. `render` never sorts nor
   reads the disk.
   A place that takes more than 0.3 s shows that it is opening, and from 3 s also how many items are
   read (`Opening` in `state/tab.rs`). That is a timer, and it ends with the reading.
3. The view draws only the rows on screen (`uniform_list`), and only those ask for thumbnails.
4. `horreo_fs::watch` tells when something changes in the folders on screen. There is no timer: an
   idle window does no work. A thread of its own asks the system to watch, because opening a folder
   of the network or of a stopped Linux distribution can take seconds.

## Copying

1. A paste makes a `Work` with the sources and the destination, and `start_job` runs it in its own
   thread.
2. The job writes to `.<id>-<n>.horreo-part` next to the destination and renames it at the end, so
   a file with its final name is always complete.
3. A name already taken stops the job, which asks the window and waits: replace, keep both or skip.
4. The progress is read four times per second while a job runs, and never otherwise.
5. Undo keeps what each job placed and takes it back: a copy goes to the trash, a move goes home.

Closing the window with jobs running asks first, cancels them and waits until they remove what they
left half done.

## Shared folders

A connected shared folder is a normal path. Listing, copying and opening files need nothing special,
and files are never copied to a temporary folder to open them.

The distributions of WSL are UNC paths too, `\\wsl.localhost\<name>`. Their names come from the
registry, which starts none of them.

- **Linux:** `gio mount smb://nas/photos`, which GVfs shows under
  `/run/user/<id>/gvfs/smb-share:server=nas,share=photos`. Hórreo calls the `gio` command and links
  no GNOME library. Passwords go to the keyring through `secret-tool`, with the scheme GNOME uses.
- **Windows:** `\\nas\photos` directly. The password goes to Windows, which saves it if asked.

A password is never logged nor written in the settings.

### A computer over SSH

Only on Linux, with the SFTP part of GVfs: `gio mount sftp://ana@nas`, shown under
`gvfs/sftp:host=nas,user=ana`. It has no shares, so its place connects and gives way to a folder:
the one of the address, or the home folder GVfs reports.

GVfs runs `ssh` itself, and Hórreo runs it too for what GVfs does not tell:

- **The identity of the server.** GVfs shows `???` as the fingerprint with OpenSSH 10. Before the
  first connection, `ssh` writes the key into a temporary file, Hórreo shows its fingerprint, and
  that same line goes to `known_hosts` if the user trusts it. A known server skips all of it.
- **Why it failed.** The message of GVfs is in the language of the system. After a failure, `ssh`
  signs in without the agent, whose keys GVfs may not reach, and its answer is read.

A server that does not get a sign in counts it against the address (`PerSourcePenalties` of
OpenSSH), so Hórreo never connects only to check.

## Hórreo as the file manager

| System | What changes | Where |
| --- | --- | --- |
| Windows | Win+E | `DisabledHotkeys` of Explorer and a process started from `Run`, both in `HKCU` |
| Windows | the folders other applications open | `Folder\shell\open` and `explore` in `HKCU\Software\Classes` |
| KDE | Meta+E | the global shortcuts service, over D-Bus (`org.kde.kglobalaccel`) |
| Linux | the application that opens folders | `inode/directory` in `~/.config/mimeapps.list` |

All of it is of the user alone and need no administrator. KDE rewrites its shortcuts file, so Hórreo
asks the service and never edits the file.

### Win+E

Until 2026 a command under `HKCU\Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}`
was enough. Windows 11 build 26200 ignores it, for the key and for the Explorer button of the task
bar, so Hórreo does this instead:

1. `DisabledHotkeys` gets an `E`, next to the letters the user had. Explorer reads it when the user
   signs in, and leaves the key free.
2. `horreo --shortcut-listener` starts with the session, registers Win+E and opens Hórreo each time.
   It waits for the key without polling and uses about 12 MB.
3. A lock in `%LOCALAPPDATA%\horreo` keeps it to one process, and tells the others that it runs.

Windows starts it up to a minute after the user signs in, and the policy `DisableCurrentUserRun` of a
company keeps it from starting. So a window of Hórreo starts it too when it does not run.

There is no keyboard hook: a hook reads every key, and security software may block it. The Explorer
button of the task bar still opens Explorer.

### The folders of other applications on Windows

An application opens a folder with the command `horreo --from-windows "C:\Users\ana\."`. The dot is
there because the path of a disk ends in a backslash, which would escape the closing quote.

"Show in folder" needs more. For example, a browser shows `photo.jpg` of Downloads:

1. The browser calls `SHOpenFolderAndSelectItems`. Windows runs the command with the folder alone.
2. Hórreo opens its window at once. A thread registers another one, never shown, in
   `IShellWindows` for 5 seconds (`telaio_app::shell_window`).
3. Windows finds that window and asks it to select `photo.jpg`.
4. Hórreo selects the file and scrolls to it.

Without step 2 the browser would wait for 20 seconds. The folder is registered under two identifiers
when it is inside the user's folder, because Windows has one from the disk and another from the user,
and each application asks with one of them.

This PC opens the home folder and the recycle bin opens the trash. The other places of Windows, such
as the Control Panel, go back to Explorer. An application that runs `explorer.exe` by itself still
opens Explorer.

## Choosing files for other programs

On Linux, Hórreo is a backend of `org.freedesktop.impl.portal.FileChooser` (`horreo-desktop/src/portal.rs`).

1. A program asks xdg-desktop-portal for a file, for example a picture.
2. The portal calls `org.freedesktop.impl.portal.desktop.horreo`, and D-Bus starts `horreo --portal`. It has no
   window and waits without working.
3. For each question it starts `horreo --choose`, which reads the question as JSON in its input. It is the usual
   window, with the files of the type asked for and the bar of `views/chooser.rs` in place of the status bar.
4. The window writes its answer in its output and ends. Without an answer, nothing was chosen. When the program
   takes its question back, the window is closed.

- `horreo.portal` is for the desktop Vesper. Another one needs its `portals.conf` to name `horreo`.
- The window does not write the settings of Hórreo.
- The types that come as MIME are turned into names with the lists of shared-mime-info.
- The window does not stay over the one that asked: gpui cannot take the window of another program as its parent.
