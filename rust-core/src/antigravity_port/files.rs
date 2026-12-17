//! The file RPCs of the original: the ones of the `languageServerService`
//! that read, write, delete and watch the files of the workspace.
//!
//! MEASURED (the machine code of the original): the body of every RPC here
//! is transcribed from the evidence of its handler (the row of the queue in
//! `artifacts/re/evidence/tasks.json`): the functions of the original that
//! it calls and the literals that it builds are the ones of that row, and
//! the message of every error is the literal of the original, verbatim.
//!
//! WHERE THE BODIES LIVE: Rust allows only ONE `impl` of a trait for a
//! type (two of them are a conflict of implementations, E0119, even when
//! the methods do not repeat: MEASURED with rustc 1.100), so the single
//! block of the service lives in the module `metadata_rpcs`: this module
//! holds the bodies of the file RPCs, as methods of the engine, and that
//! block calls them.

use crate::antigravity_rpc::contract::antigravity_localharness::{
    ReadDirRequest, ReadDirResponse, ReadFileRequest, ReadFileResponse,
};
use crate::antigravity_rpc::contract::exa_cortex_pb::{
    CreateDirectoryRequest, CreateDirectoryResponse, DeleteFileOrDirectoryRequest,
    DeleteFileOrDirectoryResponse, GetStandaloneDirRequest, GetStandaloneDirResponse,
    StatUriRequest, StatUriResponse, WatchDirectoryRequest, WatchDirectoryResponse,
    WriteFileRequest, WriteFileResponse,
};
use crate::antigravity_rpc::PortError;

use super::engine::Engine;
use super::path::Path;

/// The message of the original when the URI of a request is not a URI
/// (`errutil.WrapWithDepth(1, err, "failed to parse uri")`).
const FAILED_TO_PARSE_URI: &str = "failed to parse uri";

/// The message of the original when the directory cannot be read
/// (`errutil.WrapWithDepth(1, err, "failed to read directory")`).
const FAILED_TO_READ_DIRECTORY: &str = "failed to read directory";

/// The message of the original when the file or the directory cannot be
/// deleted (`errutil.WrapWithDepth(1, err, "failed to delete file or
/// directory")`).
const FAILED_TO_DELETE: &str = "failed to delete file or directory";

/// The message of the original when the directory cannot be created
/// (`errutil.WrapWithDepth(1, err, "failed to create directory")`).
const FAILED_TO_CREATE_DIRECTORY: &str = "failed to create directory";

/// The message of the original when the file cannot be stated
/// (`errutil.WrapWithDepth(1, err, "failed to stat uri")`).
const FAILED_TO_STAT_URI: &str = "failed to stat uri";

/// The message of the original when the app data dir is not there
/// (`errutil.WrapWithDepth(1, err, "failed to get app data dir")`).
const FAILED_TO_GET_APP_DATA_DIR: &str = "failed to get app data dir";

/// The message of the original when the request to watch has no URI
/// (`errutil.NewWithDepth(1, "no URIs provided to watch")`).
const NO_URIS_PROVIDED_TO_WATCH: &str = "no URIs provided to watch";

/// The limit of the size of the file that the original shows: 20 MB.
const MAX_DISPLAY_BYTES: u64 = 20 * 1024 * 1024;

/// The answer that the generated surface gives to the RPCs that the port
/// does not have yet: the name of the function of the original that does
/// them, with its file and its line.
const PENDING_WRITE_FILE: &str =
    "not ported yet: the original does it at third_party/jetski/language_server/rpcs_filewatching.go:146";
const PENDING_WATCH_DIRECTORY: &str =
    "not ported yet: the original does it at third_party/jetski/language_server/rpcs_filewatching.go:234";

/// The URI of a request.
///
/// MEASURED: the original hands the string of its request to
/// `fs.PathFromURIStringAndFS`, so a request WITHOUT a URI is the empty
/// URI (which the original fails to parse).
///
/// NOTE: the generated surface binds the message of the local harness
/// (`antigravity_localharness.ReadFileRequest` and
/// `antigravity_localharness.ReadDirRequest`, whose field is `path`)
/// where the original uses the message of its own package
/// (`exa.language_server_pb.ReadFileRequest` and
/// `exa.language_server_pb.ReadDirRequest`, whose field is `uri`): the
/// two messages have the same name and the generator took the first one.
fn uri_of(value: &Option<serde_json::Value>) -> String {
    match value {
        Some(serde_json::Value::String(uri)) => uri.clone(),
        Some(serde_json::Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// The content of a request: the bytes that the original writes.
fn content_of(value: &Option<serde_json::Value>) -> Vec<u8> {
    match value {
        Some(serde_json::Value::String(text)) => text.as_bytes().to_vec(),
        Some(serde_json::Value::Array(items)) => items
            .iter()
            .map(|item| item.as_u64().unwrap_or(0) as u8)
            .collect(),
        Some(serde_json::Value::Null) | None => Vec::new(),
        Some(other) => other.to_string().into_bytes(),
    }
}

/// The URI of a local path: the URI of the app data dir of the app,
/// which the original keeps in its filesystem.
fn uri_of_local(path: &std::path::Path) -> String {
    format!("file://{}", path.display())
}

/// The time of a file, in the JSON of the protobuf (`google.protobuf.
/// Timestamp`): the seconds and the nanoseconds, as strings, exactly as
/// the JSON of the protobuf renders them.
fn timestamp_of(time: std::io::Result<std::time::SystemTime>) -> serde_json::Value {
    let (seconds, nanos) = match time {
        Ok(time) => match time.duration_since(std::time::UNIX_EPOCH) {
            Ok(delta) => (delta.as_secs() as i64, delta.subsec_nanos() as i64),
            Err(_) => (0, 0),
        },
        Err(_) => (0, 0),
    };
    serde_json::json!({ "seconds": seconds.to_string(), "nanos": nanos.to_string() })
}

impl Engine {
    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_miscellaneous.go:144`):
    /// the handler joins the app data dir with "scratch" and answers with
    /// the display string of the path (`fs.Path.Join` and
    /// `fs.Path.DisplayString`); when the app data dir is not there it
    /// answers with the error "failed to get app data dir".
    pub(super) fn get_standalone_dir(
        &self,
        _request: GetStandaloneDirRequest,
    ) -> Result<GetStandaloneDirResponse, PortError> {
        let app_data = self.app_data_dir.as_ref().ok_or_else(|| PortError {
            message: FAILED_TO_GET_APP_DATA_DIR.to_string(),
        })?;
        let path = Path {
            local: app_data.clone(),
            uri: uri_of_local(app_data),
        };
        let scratch = path.join(&["scratch"]);
        Ok(GetStandaloneDirResponse {
            standalone_dir: Some(serde_json::Value::String(scratch.display_string())),
        })
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_miscellaneous.go:552`):
    /// the handler parses the URI (`fs.PathFromURIStringAndFS`), states the
    /// file (`fs.Path.Stat`) and answers with its size, its time and its
    /// URI (`fs.Path.Uri`); every failure of the original is wrapped with
    /// the message "failed to stat uri".
    ///
    /// MEASURED: the original tells the error of a file that is NOT there
    /// from the other errors with the marker of the error
    /// (`markers.Is(err, fs.ErrNotExist)`) and reports only the
    /// unexpected ones (`errorreport.ReportErrorContext`); the port
    /// answers every failure with the message of the original.
    ///
    /// NOTE: the field `file_type` of the answer of the original is the
    /// enumeration `FileType` of its protocol
    /// (`third_party/jetski/language_server_pb/language_server.pb.go:729`);
    /// the numbers of that enumeration are NOT in the evidence that this
    /// repository carries (the contract of the messages does not carry the
    /// enumerations), so the field is left empty: the port does not invent
    /// a value that the original may not use.
    pub(super) fn stat_uri(&self, request: StatUriRequest) -> Result<StatUriResponse, PortError> {
        let path = Path::from_uri(&uri_of(&request.uri)).map_err(|_| PortError {
            message: FAILED_TO_STAT_URI.to_string(),
        })?;
        let meta = path.stat().map_err(|_| PortError {
            message: FAILED_TO_STAT_URI.to_string(),
        })?;
        Ok(StatUriResponse {
            file_type: None,
            mod_time: Some(timestamp_of(meta.modified())),
            normalized_uri: Some(serde_json::Value::String(path.uri().to_string())),
            size: Some(meta.len()),
        })
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_filewatching.go:28`):
    /// the handler parses the URI (`fs.PathFromURIStringAndFS`), states the
    /// file (`fs.Path.Stat`) and refuses to show it when it is bigger than
    /// 20 MB, with the message "file size (%d MB) exceeds 20MB display
    /// limit" (`fmt.errorf`).
    ///
    /// MEASURED: the original also states the LANGUAGE of the file
    /// (`enry.GetLanguage`, with the extension of its name and a table of
    /// languages) and answers it in the field `language` of its response;
    /// the message of the generated surface (`antigravity_localharness.
    /// ReadFileResponse`) has no such field, so the port answers the
    /// content of the file.
    ///
    /// NOTE: the row of the queue of this RPC carries ONE literal (the
    /// limit of the size), so the messages that the original wraps the
    /// other errors with are NOT in the evidence: the port answers with the
    /// error of the operation itself.
    pub(super) fn read_file(
        &self,
        request: ReadFileRequest,
    ) -> Result<ReadFileResponse, PortError> {
        let path = Path::from_uri(&uri_of(&request.path)).map_err(|e| PortError { message: e })?;
        let meta = path.stat().map_err(|e| PortError { message: e })?;
        if meta.len() > MAX_DISPLAY_BYTES {
            return Err(PortError {
                message: format!(
                    "file size ({} MB) exceeds 20MB display limit",
                    meta.len() / (1024 * 1024)
                ),
            });
        }
        let content = path.read_file().map_err(|e| PortError { message: e })?;
        Ok(ReadFileResponse {
            content: Some(serde_json::Value::String(
                String::from_utf8_lossy(&content).to_string(),
            )),
            truncated: None,
        })
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_filewatching.go:146`):
    /// the handler parses the URI (`fs.PathFromURIStringAndFS`), states
    /// the file (`fs.Path.Stat`), creates the directory of it
    /// (`fs.Path.Dir` and `fs.Path.MkdirAll`) and writes it
    /// (`fs.Path.WriteFile`).
    ///
    /// NOTE: the row of the queue of this RPC carries NO literal, so the
    /// messages that the original wraps its errors with are NOT in the
    /// evidence: the port answers with the error of the operation itself.
    ///
    /// NOTE: when the file is there and the request does not ask to
    /// overwrite it, the original refuses with an error that it builds
    /// with `errutil.NewWithDepth` and a message that the evidence of the
    /// binary does NOT carry; the port does not invent one: it names the
    /// function of the original that does it.
    pub(super) fn write_file(
        &self,
        request: WriteFileRequest,
    ) -> Result<WriteFileResponse, PortError> {
        let path = Path::from_uri(&uri_of(&request.uri)).map_err(|e| PortError { message: e })?;
        let overwrite = request.overwrite.as_deref() == Some("true");
        if !overwrite && path.stat().is_ok() {
            return Err(PortError {
                message: PENDING_WRITE_FILE.to_string(),
            });
        }
        let dir = path.dir();
        dir.mkdir_all().map_err(|e| PortError { message: e })?;
        path.write_file(&content_of(&request.content))
            .map_err(|e| PortError { message: e })?;
        Ok(WriteFileResponse::default())
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_filewatching.go:168`):
    /// the handler parses the URI (`fs.PathFromURIStringAndFS`), reads the
    /// directory (`fs.Path.ReadDir`) and answers with the URI of every
    /// entry (`fs.Path.Join` and `fs.Path.Uri`).
    ///
    /// NOTE: the original answers the type of every entry with the
    /// enumeration `FileType` of its protocol
    /// (`third_party/jetski/language_server_pb/language_server.pb.go:729`);
    /// the numbers of that enumeration are NOT in the evidence that this
    /// repository carries, so the port answers the URI of the entry only.
    pub(super) fn read_dir(&self, request: ReadDirRequest) -> Result<ReadDirResponse, PortError> {
        let path = Path::from_uri(&uri_of(&request.path)).map_err(|_| PortError {
            message: FAILED_TO_PARSE_URI.to_string(),
        })?;
        let entries = path.read_dir().map_err(|_| PortError {
            message: FAILED_TO_READ_DIRECTORY.to_string(),
        })?;
        let entries = entries
            .iter()
            .map(|entry| serde_json::json!({ "uri": entry.uri() }))
            .collect();
        Ok(ReadDirResponse {
            entries,
            truncated: None,
        })
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_filewatching.go:202`):
    /// the handler parses the URI (`fs.PathFromURIStringAndFS`) and
    /// removes the file or the directory (`fs.Path.RemoveAll`).
    pub(super) fn delete_file_or_directory(
        &self,
        request: DeleteFileOrDirectoryRequest,
    ) -> Result<DeleteFileOrDirectoryResponse, PortError> {
        let path = Path::from_uri(&uri_of(&request.uri)).map_err(|_| PortError {
            message: FAILED_TO_PARSE_URI.to_string(),
        })?;
        path.remove_all().map_err(|_| PortError {
            message: FAILED_TO_DELETE.to_string(),
        })?;
        Ok(DeleteFileOrDirectoryResponse::default())
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_filewatching.go:216`):
    /// the handler parses the URI (`fs.PathFromURIStringAndFS`) and
    /// creates the directory (`fs.Path.MkdirAll`).
    pub(super) fn create_directory(
        &self,
        request: CreateDirectoryRequest,
    ) -> Result<CreateDirectoryResponse, PortError> {
        let path = Path::from_uri(&uri_of(&request.uri)).map_err(|_| PortError {
            message: FAILED_TO_PARSE_URI.to_string(),
        })?;
        path.mkdir_all().map_err(|_| PortError {
            message: FAILED_TO_CREATE_DIRECTORY.to_string(),
        })?;
        Ok(CreateDirectoryResponse::default())
    }

    /// MEASURED (the machine code of the original,
    /// `third_party/jetski/language_server/rpcs_filewatching.go:234`):
    /// the handler refuses the request when it has no URI, with the message
    /// "no URIs provided to watch" (`errutil.NewWithDepth`); with URIs it
    /// opens a watcher (`fsnotify.NewWatcher`), watches every directory
    /// (`fs.Path.LocalPath`, `fs.AbsolutePath`) and reports every change
    /// to the IDE (`errorreport.ReportError`, `log.ctxlogf`).
    ///
    /// NOTE: the watcher and the report are NOT ported (the watcher is a
    /// dependency of the original that this port does not add), so the
    /// port names the function of the original that does it.
    pub(super) fn watch_directory(
        &self,
        request: WatchDirectoryRequest,
    ) -> Result<WatchDirectoryResponse, PortError> {
        if request.uris.is_empty() {
            return Err(PortError {
                message: NO_URIS_PROVIDED_TO_WATCH.to_string(),
            });
        }
        Err(PortError {
            message: PENDING_WATCH_DIRECTORY.to_string(),
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::antigravity_rpc::LanguageServerService;

    /// A directory of the test, with a name of its own.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("megadaemon-port-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("the directory of the test");
        dir
    }

    /// The URI of a file of the test.
    fn uri_of_file(path: &std::path::Path) -> String {
        format!("file://{}", path.display())
    }

    #[test]
    fn the_rpc_that_reads_a_directory_answers_the_message_of_the_original_when_the_uri_is_not_one()
    {
        let engine = Engine::new();
        let request = ReadDirRequest {
            path: Some(serde_json::json!("not a uri")),
            ..Default::default()
        };
        let error = LanguageServerService::read_dir(&engine, request)
            .expect_err("the URI of the request is not one");
        assert_eq!(error.message, "failed to parse uri");
    }

    #[test]
    fn the_rpc_that_creates_a_directory_answers_the_message_of_the_original_when_the_uri_is_not_one(
    ) {
        let engine = Engine::new();
        let request = CreateDirectoryRequest {
            uri: Some(serde_json::json!("not a uri")),
        };
        let error = LanguageServerService::create_directory(&engine, request)
            .expect_err("the URI of the request is not one");
        assert_eq!(error.message, "failed to parse uri");
    }

    #[test]
    fn the_rpc_that_deletes_a_file_answers_the_message_of_the_original_when_the_uri_is_not_one() {
        let engine = Engine::new();
        let request = DeleteFileOrDirectoryRequest {
            uri: Some(serde_json::json!("not a uri")),
        };
        let error = LanguageServerService::delete_file_or_directory(&engine, request)
            .expect_err("the URI of the request is not one");
        assert_eq!(error.message, "failed to parse uri");
    }

    #[test]
    fn the_rpc_that_reads_a_file_refuses_the_files_bigger_than_the_limit_of_the_original() {
        let dir = scratch("read-file-limit");
        let file = dir.join("big.txt");
        let handle = std::fs::File::create(&file).expect("the file of the test");
        handle
            .set_len(21 * 1024 * 1024)
            .expect("the size of the file of the test");
        drop(handle);
        let engine = Engine::new();
        let request = ReadFileRequest {
            path: Some(serde_json::json!(uri_of_file(&file))),
            ..Default::default()
        };
        let error = LanguageServerService::read_file(&engine, request)
            .expect_err("the file is bigger than the limit of the original");
        assert_eq!(
            error.message,
            "file size (21 MB) exceeds 20MB display limit"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_reads_a_file_answers_the_content_of_the_file() {
        let dir = scratch("read-file");
        let file = dir.join("note.txt");
        std::fs::write(&file, b"hello").expect("the file of the test");
        let engine = Engine::new();
        let request = ReadFileRequest {
            path: Some(serde_json::json!(uri_of_file(&file))),
            ..Default::default()
        };
        let response = LanguageServerService::read_file(&engine, request)
            .expect("the file of the test is there");
        assert_eq!(response.content, Some(serde_json::json!("hello")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_reads_a_directory_answers_the_uri_of_every_entry() {
        let dir = scratch("read-dir");
        std::fs::write(dir.join("a.txt"), b"a").expect("the file of the test");
        std::fs::create_dir(dir.join("sub")).expect("the directory of the test");
        let engine = Engine::new();
        let request = ReadDirRequest {
            path: Some(serde_json::json!(uri_of_file(&dir))),
            ..Default::default()
        };
        let response = LanguageServerService::read_dir(&engine, request)
            .expect("the directory of the test is there");
        let uris: Vec<String> = response
            .entries
            .iter()
            .map(|entry| {
                entry
                    .get("uri")
                    .and_then(|uri| uri.as_str())
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        assert_eq!(
            uris,
            vec![
                format!("{}/a.txt", uri_of_file(&dir)),
                format!("{}/sub", uri_of_file(&dir)),
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_creates_a_directory_creates_it() {
        let dir = scratch("create-directory");
        let created = dir.join("one/two");
        let engine = Engine::new();
        let request = CreateDirectoryRequest {
            uri: Some(serde_json::json!(uri_of_file(&created))),
        };
        LanguageServerService::create_directory(&engine, request)
            .expect("the directory of the test is created");
        assert!(created.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_deletes_a_file_removes_it() {
        let dir = scratch("delete-file");
        let file = dir.join("gone.txt");
        std::fs::write(&file, b"x").expect("the file of the test");
        let engine = Engine::new();
        let request = DeleteFileOrDirectoryRequest {
            uri: Some(serde_json::json!(uri_of_file(&file))),
        };
        LanguageServerService::delete_file_or_directory(&engine, request)
            .expect("the file of the test is deleted");
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_deletes_a_directory_removes_it_and_its_content() {
        let dir = scratch("delete-directory");
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).expect("the directory of the test");
        std::fs::write(sub.join("inside.txt"), b"x").expect("the file of the test");
        let engine = Engine::new();
        let request = DeleteFileOrDirectoryRequest {
            uri: Some(serde_json::json!(uri_of_file(&sub))),
        };
        LanguageServerService::delete_file_or_directory(&engine, request)
            .expect("the directory of the test is deleted");
        assert!(!sub.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_writes_a_file_writes_it() {
        let dir = scratch("write-file");
        let file = dir.join("one/two/note.txt");
        let engine = Engine::new();
        let request = WriteFileRequest {
            uri: Some(serde_json::json!(uri_of_file(&file))),
            content: Some(serde_json::json!("hello")),
            ..Default::default()
        };
        LanguageServerService::write_file(&engine, request)
            .expect("the file of the test is written");
        assert_eq!(
            std::fs::read_to_string(&file).expect("the file of the test"),
            "hello"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_writes_a_file_refuses_to_overwrite_a_file_that_is_there() {
        let dir = scratch("write-file-overwrite");
        let file = dir.join("note.txt");
        std::fs::write(&file, b"old").expect("the file of the test");
        let engine = Engine::new();
        let request = WriteFileRequest {
            uri: Some(serde_json::json!(uri_of_file(&file))),
            content: Some(serde_json::json!("new")),
            ..Default::default()
        };
        let error = LanguageServerService::write_file(&engine, request)
            .expect_err("the file is there and the request does not overwrite it");
        assert_eq!(error.message, PENDING_WRITE_FILE);
        assert_eq!(
            std::fs::read_to_string(&file).expect("the file of the test"),
            "old"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_states_a_uri_answers_the_size_and_the_uri_of_the_file() {
        let dir = scratch("stat-uri");
        let file = dir.join("note.txt");
        std::fs::write(&file, b"hello").expect("the file of the test");
        let engine = Engine::new();
        let request = StatUriRequest {
            uri: Some(serde_json::json!(uri_of_file(&file))),
        };
        let response = LanguageServerService::stat_uri(&engine, request)
            .expect("the file of the test is there");
        assert_eq!(response.size, Some(5));
        assert_eq!(
            response.normalized_uri,
            Some(serde_json::json!(uri_of_file(&file)))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_states_a_uri_answers_the_message_of_the_original_when_the_file_is_not_there() {
        let dir = scratch("stat-uri-missing");
        let file = dir.join("missing.txt");
        let engine = Engine::new();
        let request = StatUriRequest {
            uri: Some(serde_json::json!(uri_of_file(&file))),
        };
        let error = LanguageServerService::stat_uri(&engine, request)
            .expect_err("the file of the test is not there");
        assert_eq!(error.message, "failed to stat uri");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_rpc_that_answers_the_standalone_dir_answers_the_error_of_the_original_without_an_app_data_dir(
    ) {
        let engine = Engine::new();
        let error = LanguageServerService::get_standalone_dir(&engine, Default::default())
            .expect_err("the engine has no app data dir");
        assert_eq!(error.message, "failed to get app data dir");
    }

    #[test]
    fn the_rpc_that_answers_the_standalone_dir_answers_the_scratch_of_the_app_data_dir() {
        let engine = Engine {
            app_data_dir: Some(std::path::PathBuf::from("/data/data/com.agy.app/files")),
            ..Engine::new()
        };
        let response = LanguageServerService::get_standalone_dir(&engine, Default::default())
            .expect("the engine has an app data dir");
        assert_eq!(
            response.standalone_dir,
            Some(serde_json::json!("/data/data/com.agy.app/files/scratch"))
        );
    }

    #[test]
    fn the_rpc_that_watches_a_directory_without_uris_answers_the_message_of_the_original() {
        let engine = Engine::new();
        let error = LanguageServerService::watch_directory(&engine, Default::default())
            .expect_err("the request has no URI to watch");
        assert_eq!(error.message, "no URIs provided to watch");
    }
}
