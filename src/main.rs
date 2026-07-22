use pop_launcher_toolkit::{
    launcher::{IconSource, PluginResponse, PluginSearchResult},
    plugin_trait::{PluginExt, async_trait},
};
use rusqlite::{Connection, OpenFlags, Result};
use std::{
    borrow::Cow,
    env::home_dir,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    str::FromStr,
};

const VSCODE_CONFIG_PATH: &str = ".vscode-shared/sharedStorage/state.vscdb";

pub fn mime_from_path(path: &Path) -> Cow<'static, str> {
    if path.is_dir() {
        Cow::Borrowed("inode/directory")
    } else if let Some(guess) = new_mime_guess::from_path(path).first() {
        Cow::Owned(guess.essence_str().to_owned())
    } else {
        Cow::Borrowed("text/plain")
    }
}

/// Launches a file with its default application via `xdg-open`.
pub fn xdg_open<S: AsRef<OsStr>>(file: S) {
    let mut first_command = Command::new("code");

    first_command.arg(file);

    if first_command.spawn().is_err() {
        eprintln!(
            "The path `{}` is not a correct code executable binary file.",
            "code"
        );
    }
}

enum LauncherType {
    // Workspace,
    Folder,
    File,
}

struct LauncerEntry {
    // launcer_type: LauncherType,
    name: String,
    description: String,
    full_path: PathBuf,
    // full_path_str: String,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DbEntry {
    //   workspace?: DbWorkspace;
    folder_uri: Option<String>,
    file_uri: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DbRecentlyOpened {
    entries: Vec<DbEntry>,
}

fn get_vscode_config_path() -> Option<PathBuf> {
    let mut path = match home_dir() {
        None => return None,
        Some(val) => val,
    };
    path.push(VSCODE_CONFIG_PATH);

    Some(path)
}

fn query(vscode_path: PathBuf) -> Result<String> {
    let conn = Connection::open_with_flags(
        vscode_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let query_result: String = conn.query_row(
        "SELECT value FROM ItemTable WHERE key = 'history.recentlyOpenedPathsList'",
        [],
        |row| row.get(0),
    )?;

    Ok(query_result)
}

fn parse_query(query_res: String) -> Result<DbRecentlyOpened, serde_json::Error> {
    let parsed: DbRecentlyOpened = serde_json::from_str(query_res.as_str())?;

    Ok(parsed)
}

fn get_name_from_item(path_str: String) -> Option<String> {
    let path = PathBuf::from(path_str);
    let name_part = match path.iter().last() {
        None => return None,
        Some(val) => val,
    };

    match name_part.to_str() {
        None => return None,
        Some(val) => match String::from_str(val) {
            Err(_e) => return None,
            Ok(val) => return Some(val),
        },
    }
}

fn get_description_from_item(path_str: String) -> Option<String> {
    let mut path = PathBuf::from(path_str);
    path.pop();

    match path.to_str() {
        None => return None,
        Some(val) => match String::from_str(val) {
            Err(_e) => return None,
            Ok(val) => return Some(val),
        },
    }
}

fn get_path_from_vscode_entry(path: String) -> String {
    if path.starts_with("file://") {
        path.replacen("file://", "", 1)
    } else {
        path
    }
}

fn get_item_from_query_result(query_result: &DbEntry) -> Option<LauncerEntry> {
    let (_path, _launcher_type) = if query_result.folder_uri.is_some() {
        (query_result.folder_uri.clone(), Some(LauncherType::Folder))
    } else if query_result.file_uri.is_some() {
        (query_result.file_uri.clone(), Some(LauncherType::File))
    } else {
        (None, None)
    };

    let path = match _path {
        None => return None,
        Some(val) => get_path_from_vscode_entry(val),
    };
    // let launcher_type = match _launcher_type {
    //     None => return None,
    //     Some(val) => val,
    // };
    let name = match get_name_from_item(path.clone()) {
        None => return None,
        Some(val) => val,
    };
    let description = match get_description_from_item(path.clone()) {
        None => return None,
        Some(val) => val,
    };

    Some(LauncerEntry {
        // launcer_type: launcher_type,
        description,
        name,
        full_path: PathBuf::from(path.clone()),
        // full_path_str: path,
    })
}

#[derive(Default)]
pub struct App {
    search_results: Vec<LauncerEntry>,
}

#[async_trait]
impl PluginExt for App {
    fn name(&self) -> &str {
        "vsr"
    }

    async fn activate(&mut self, id: u32) {
        if let Some(uri) = self.search_results.get(id as usize) {
            xdg_open(uri.full_path.as_os_str());
            self.respond_with(PluginResponse::Close).await;
        }
    }

    async fn search(&mut self, _search: &str) {
        self.respond_with(PluginResponse::Clear).await;
        self.search_results.clear();
        let vscode_path = match get_vscode_config_path() {
            None => {
                return self
                    .respond_with(PluginResponse::Append(PluginSearchResult {
                        id: 0,
                        name: String::from("Could not find vscode path. Is vscode installed?"),
                        ..Default::default()
                    }))
                    .await;
            }
            Some(val) => val,
        };
        let query_result = match query(vscode_path) {
            Err(e) => {
                println!("err 1 = {}", e);
                return self
                    .respond_with(PluginResponse::Append(PluginSearchResult {
                        id: 0,
                        name: String::from("No recent vscode projects found. Is vscode installed?"),
                        ..Default::default()
                    }))
                    .await;
            }
            Ok(val) => val,
        };
        let result = match parse_query(query_result) {
            Ok(query_result) => query_result,
            Err(e) => {
                tracing::error!("failed to spawn fdfind process: {}", e);

                let _ = self
                    .respond_with(PluginResponse::Append(PluginSearchResult {
                        id: 0,
                        name: String::from("No recent vscode projects found"),
                        ..Default::default()
                    }))
                    .await;

                return;
            }
        };

        let mut id = 0;

        for line in result.entries.iter() {
            let parsed_entry = match get_item_from_query_result(line) {
                None => return,
                Some(val) => val,
            };
            let entry = PluginSearchResult {
                id,
                description: parsed_entry.description.clone(),
                name: parsed_entry.name.clone(),
                icon: Some(IconSource::Mime(mime_from_path(
                    parsed_entry.full_path.as_path(),
                ))),
                ..Default::default()
            };
            let response = PluginResponse::Append(entry.clone());

            println!("desc = {}", entry.description.clone());
            println!("name = {}", entry.name.clone());
            println!("id = {}", entry.id.clone());

            self.respond_with(response).await;
            self.search_results.push(parsed_entry);

            id += 1;
        }

        self.respond_with(PluginResponse::Finished).await;
    }
}

#[tokio::main]
async fn main() {
    App::default().run().await
}
