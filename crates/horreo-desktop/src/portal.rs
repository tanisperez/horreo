//! Hórreo as the one that chooses files for the other programs: a backend of the `FileChooser` of
//! xdg-desktop-portal. D-Bus starts this process, which has no window. Each question is answered by
//! a window in a process of its own, which gets it in its input and answers in its output.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::io::{Read as _, Write as _};
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::{fs, io, thread};

use horreo_core::choose::{Answer, Ask, Choice, FileType, Question};
use zbus::object_server::ObjectServer;
use zbus::zvariant::{DeserializeDict, ObjectPath, SerializeDict, Type};

use crate::DesktopError;
use crate::entry::data_folders;

/// Runs the service, and then the window of one question.
pub const SERVICE: &str = "--portal";
pub const WINDOW: &str = "--choose";

const NAME: &str = "org.freedesktop.impl.portal.desktop.horreo";
const PATH: &str = "/org/freedesktop/portal/desktop";

/// How a question ended, as the portal says it.
const CHOSEN: u32 = 0;
const CANCELLED: u32 = 1;
const FAILED: u32 = 2;

/// The name of a type and its patterns: 0 before a name with stars, 1 before a MIME type.
type Filter = (String, Vec<(u32, String)>);

/// The id, the label, the id and the label of each option, and the id of the one in use.
type AskedChoice = (String, String, Vec<(String, String)>, String);

const GLOB: u32 = 0;
const MIME: u32 = 1;

/// What the three methods ask. The paths are bytes that end in zero.
#[derive(Debug, Default, DeserializeDict, Type)]
#[zvariant(signature = "dict")]
struct Options {
    accept_label: Option<String>,
    multiple: Option<bool>,
    directory: Option<bool>,
    filters: Option<Vec<Filter>>,
    current_filter: Option<Filter>,
    choices: Option<Vec<AskedChoice>>,
    current_name: Option<String>,
    current_folder: Option<Vec<u8>>,
    current_file: Option<Vec<u8>>,
    files: Option<Vec<Vec<u8>>>,
}

#[derive(Debug, Default, SerializeDict, Type)]
#[zvariant(signature = "dict")]
struct Results {
    uris: Option<Vec<String>>,
    choices: Option<Vec<(String, String)>>,
    current_filter: Option<Filter>,
    writable: Option<bool>,
}

struct FileChooser {
    /// Kept from the start: an update takes the file of a process that runs.
    program: PathBuf,
}

#[zbus::interface(name = "org.freedesktop.impl.portal.FileChooser")]
impl FileChooser {
    async fn open_file(
        &self,
        handle: ObjectPath<'_>,
        _app_id: String,
        _parent: String,
        title: String,
        options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        let several = options.multiple.unwrap_or_default();
        let ask = match options.directory.unwrap_or_default() {
            true => Ask::Folder { several },
            false => Ask::Open { several },
        };
        self.answer(handle, ask, title, options, server).await
    }

    async fn save_file(
        &self,
        handle: ObjectPath<'_>,
        _app_id: String,
        _parent: String,
        title: String,
        mut options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        let file = options.current_file.take().map(path);
        let name = options.current_name.take();
        let name = name.or_else(|| Some(file.as_ref()?.file_name()?.to_string_lossy().into()));
        if let Some(folder) = file.as_deref().and_then(Path::parent) {
            options.current_folder = Some(folder.as_os_str().as_bytes().to_vec());
        }
        // Only a name: the program does not choose the folder with it.
        let name = name.unwrap_or_default().replace('/', "_");
        self.answer(handle, Ask::Save { name }, title, options, server)
            .await
    }

    async fn save_files(
        &self,
        handle: ObjectPath<'_>,
        _app_id: String,
        _parent: String,
        title: String,
        mut options: Options,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (u32, Results) {
        let names = options.files.take().unwrap_or_default();
        let names = names.into_iter().map(|name| path(name).into()).collect();
        self.answer(handle, Ask::SaveAll { names }, title, options, server)
            .await
    }

    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        4
    }
}

impl FileChooser {
    async fn answer(
        &self,
        handle: ObjectPath<'_>,
        ask: Ask,
        title: String,
        options: Options,
        server: &ObjectServer,
    ) -> (u32, Results) {
        let open = !ask.is_save();
        let mut filters = options.filters.unwrap_or_default();
        // Alone, it is the only type that the program wants.
        if let (true, Some(only)) = (filters.is_empty(), &options.current_filter) {
            filters.push(only.clone());
        }
        let current = options
            .current_filter
            .and_then(|current| filters.iter().position(|filter| *filter == current));
        let question = Question {
            ask,
            title,
            accept: options.accept_label.map(|label| without_mark(&label)),
            // One that is gone would only show an error.
            folder: options
                .current_folder
                .map(path)
                .filter(|folder| folder.is_absolute() && folder.is_dir())
                .map(Into::into),
            types: types(&filters),
            current: current.unwrap_or_default(),
            choices: options
                .choices
                .unwrap_or_default()
                .into_iter()
                .map(|(id, label, options, chosen)| Choice {
                    id,
                    label: without_mark(&label),
                    chosen: match (chosen.is_empty(), options.first()) {
                        (true, Some((first, _))) => first.clone(),
                        _ => chosen,
                    },
                    options,
                })
                .collect(),
        };
        match self.ask(handle, &question, server).await {
            Ok(Some(answer)) => {
                let results = Results {
                    uris: Some(answer.paths.iter().map(|path| uri(path)).collect()),
                    choices: Some(answer.choices),
                    current_filter: filters.into_iter().nth(answer.current),
                    writable: open.then_some(true),
                };
                (CHOSEN, results)
            }
            Ok(None) => (CANCELLED, Results::default()),
            Err(error) => {
                log::warn!("could not ask for a file: {error}");
                (FAILED, Results::default())
            }
        }
    }

    /// Opens the window and waits for it. None when nothing was chosen.
    async fn ask(
        &self,
        handle: ObjectPath<'_>,
        question: &Question,
        server: &ObjectServer,
    ) -> zbus::Result<Option<Answer>> {
        let question = serde_json::to_vec(question).map_err(io::Error::from)?;
        let mut window = Command::new(&self.program)
            .arg(WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let (input, output) = (window.stdin.take(), window.stdout.take());
        let window = Arc::new(Mutex::new(window));
        let (done, answer) = async_channel::bounded(1);
        let waits = window.clone();
        thread::spawn(move || {
            // Writing first is fine: the window reads everything before it writes.
            let _ = input.map(|mut input| input.write_all(&question));
            let mut text = String::new();
            let _ = output.map(|mut output| output.read_to_string(&mut text));
            let _ = lock(&waits).wait();
            let _ = done.try_send(text);
        });
        // The program may take its question back.
        let asked = server.at(&handle, Asked(window)).await;
        let answer = answer.recv().await.unwrap_or_default();
        if asked? {
            server.remove::<Asked, _>(&handle).await?;
        }
        Ok(read_answer(&answer))
    }
}

/// The question of the window of this process.
pub fn question() -> io::Result<Question> {
    Ok(serde_json::from_reader(io::stdin().lock())?)
}

/// Gives the answer of the window of this process.
pub fn tell(answer: &Answer) -> io::Result<()> {
    let mut line = serde_json::to_vec(answer)?;
    line.push(b'\n');
    let mut output = io::stdout().lock();
    output.write_all(&line)?;
    output.flush()
}

/// The last line: a library may have written something before.
fn read_answer(text: &str) -> Option<Answer> {
    serde_json::from_str(text.lines().last()?).ok()
}

/// A question that waits for its answer.
struct Asked(Arc<Mutex<Child>>);

#[zbus::interface(name = "org.freedesktop.impl.portal.Request")]
impl Asked {
    fn close(&self) {
        let _ = lock(&self.0).kill();
    }
}

fn lock(window: &Mutex<Child>) -> std::sync::MutexGuard<'_, Child> {
    window.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Answers the questions until the session ends.
pub fn serve(program: PathBuf) -> Result<(), DesktopError> {
    let _bus = zbus::blocking::connection::Builder::session()?
        .serve_at(PATH, FileChooser { program })?
        .name(NAME)?
        .build()?;
    log::info!("choosing files for the other programs");
    loop {
        thread::park();
    }
}

fn path(mut bytes: Vec<u8>) -> PathBuf {
    if let Some(end) = bytes.iter().position(|byte| *byte == 0) {
        bytes.truncate(end);
    }
    OsString::from_vec(bytes).into()
}

/// The address of a file, with every byte that is not plain as `%20`.
fn uri(path: &OsStr) -> String {
    let mut uri = "file://".to_string();
    for byte in path.as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'.' | b'_' | b'~' => {
                uri.push(char::from(*byte));
            }
            byte => uri.push_str(&format!("%{byte:02X}")),
        }
    }
    uri
}

/// A label without the mark of its key: `_Open`.
fn without_mark(label: &str) -> String {
    let mut letters = label.chars();
    let mut plain = String::new();
    while let Some(letter) = letters.next() {
        // Two are one that is seen.
        plain.extend(match letter {
            '_' => letters.next(),
            letter => Some(letter),
        });
    }
    plain
}

fn types(filters: &[Filter]) -> Vec<FileType> {
    let mimes = filters.iter().flat_map(|(_, rules)| rules);
    let known = match mimes.into_iter().any(|(kind, _)| *kind == MIME) {
        true => Mimes::read(),
        false => Mimes::default(),
    };
    filters
        .iter()
        .map(|(label, rules)| known.file_type(label, rules))
        .collect()
}

/// What the computer knows of the MIME types.
#[derive(Default)]
struct Mimes {
    /// The type and its pattern.
    patterns: Vec<(String, String)>,
    /// What each type also is: a page of HTML is a text.
    parents: HashMap<String, Vec<String>>,
}

impl Mimes {
    fn read() -> Self {
        let read = |name: &str| {
            let files = data_folders().into_iter();
            let files =
                files.filter_map(|folder| fs::read_to_string(folder.join("mime").join(name)).ok());
            files.collect::<Vec<_>>().join("\n")
        };
        Self::of(&read("globs2"), &read("subclasses"))
    }

    fn of(globs: &str, subclasses: &str) -> Self {
        let patterns = globs.lines().filter_map(|line| {
            let mut parts = line.split(':').skip(1);
            Some((parts.next()?.to_string(), parts.next()?.to_string()))
        });
        let mut parents: HashMap<String, Vec<String>> = HashMap::new();
        for (kind, parent) in subclasses.lines().filter_map(|line| line.split_once(' ')) {
            let parents = parents.entry(kind.to_string()).or_default();
            parents.push(parent.to_string());
        }
        Self {
            patterns: patterns.collect(),
            parents,
        }
    }

    /// Whether `kind` is `wanted`, such as `image/*`, by itself or by what it also is.
    fn is(&self, kind: &str, wanted: &str, depth: usize) -> bool {
        let same = match wanted.strip_suffix('*') {
            Some(start) => kind.starts_with(start),
            None => kind == wanted,
        };
        let parents = self.parents.get(kind).into_iter().flatten();
        // The lists are of other programs: one that goes around must end.
        same || (depth < 8
            && parents
                .into_iter()
                .any(|parent| self.is(parent, wanted, depth + 1)))
    }

    fn file_type(&self, label: &str, rules: &[(u32, String)]) -> FileType {
        let label = label.to_string();
        let mut patterns = Vec::new();
        for (kind, rule) in rules {
            match (*kind, rule.as_str()) {
                (GLOB, _) => patterns.push(rule.clone()),
                (MIME, "*/*" | "application/octet-stream") => patterns.push("*".to_string()),
                (MIME, wanted) => {
                    let found = self.patterns.iter();
                    let found = found.filter(|(kind, _)| self.is(kind, wanted, 0));
                    patterns.extend(found.map(|(_, pattern)| pattern.clone()));
                    // Nobody knows how its files are called: hiding them all would be worse.
                    if patterns.is_empty() {
                        patterns.push("*".to_string());
                    }
                }
                _ => {}
            }
        }
        FileType { label, patterns }
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_path_ends_in_zero_and_its_address_is_plain() {
        let path = path(b"/home/ana/A\xc3\xb1o 1.txt\0".to_vec());
        assert_eq!(path, Path::new("/home/ana/Año 1.txt"));
        assert_eq!(uri(path.as_os_str()), "file:///home/ana/A%C3%B1o%201.txt");
    }

    #[test]
    fn the_options_are_read_as_the_bus_writes_them() {
        use zbus::zvariant::{LE, Value, serialized::Context, to_bytes};
        let folder = b"/home/ana\0".to_vec();
        let sent = HashMap::from([
            ("current_folder", Value::from(folder.clone())),
            ("multiple", Value::from(true)),
            ("unknown", Value::from(1_u32)),
        ]);
        let context = Context::new_dbus(LE, 0);
        let bytes = to_bytes(context, &sent).expect("written");
        let (options, _) = bytes.deserialize::<Options>().expect("read");
        assert_eq!(options.current_folder, Some(folder));
        assert_eq!(options.multiple, Some(true));
    }

    #[test]
    fn a_label_loses_the_mark_of_its_key() {
        assert_eq!(without_mark("_Open"), "Open");
        assert_eq!(without_mark("Save __all_"), "Save _all");
    }

    #[test]
    fn a_type_has_the_names_of_what_it_is() {
        let mimes = Mimes::of(
            "# A comment\n50:image/png:*.png\n50:image/jpeg:*.jpg\n50:text/plain:*.txt\n50:text/html:*.html\n",
            "text/html text/plain\na/b a/c\na/c a/b\n",
        );
        let patterns = |rules: &[(u32, &str)]| {
            let rules: Vec<_> = rules
                .iter()
                .map(|(kind, rule)| (*kind, rule.to_string()))
                .collect();
            mimes.file_type("x", &rules).patterns
        };
        assert_eq!(patterns(&[(MIME, "image/*")]), ["*.png", "*.jpg"]);
        assert_eq!(patterns(&[(MIME, "text/plain")]), ["*.txt", "*.html"]);
        assert_eq!(
            patterns(&[(GLOB, "*.ods"), (MIME, "image/png")]),
            ["*.ods", "*.png"]
        );
        assert_eq!(patterns(&[(MIME, "a/d")]), ["*"]);
    }

    #[test]
    fn the_answer_is_the_last_line() {
        let answer = Answer {
            paths: vec!["/a".into()],
            current: 1,
            choices: Vec::new(),
        };
        let line = serde_json::to_string(&answer).expect("json");
        assert_eq!(read_answer(&format!("noise\n{line}\n")), Some(answer));
        assert_eq!(read_answer(""), None);
        assert_eq!(read_answer("noise\n"), None);
    }
}
