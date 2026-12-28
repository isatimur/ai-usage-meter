use crate::Tool;
use crate::parsers::file_sources;
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

const ACCOUNTS_FILE: &str = "accounts.json";
const DEFAULT_NAME: &str = "Default";
const MAX_NAME_CHARS: usize = 40;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    tool: Tool,
    name: String,
    folder: PathBuf,
    is_default: bool,
}

#[derive(Serialize, Deserialize)]
struct StoredAccount {
    tool: String,
    name: String,
    folder: String,
}

#[derive(Serialize, Deserialize)]
struct StoredAccounts<T> {
    accounts: Vec<T>,
}

#[derive(Debug, Default)]
pub struct UsableAccounts {
    pub accounts: Option<Vec<Account>>,
    pub file_problems: Vec<String>,
}

impl UsableAccounts {
    pub fn problems(&self, home: &Path) -> Vec<String> {
        let mut all = self.file_problems.clone();
        if let Some(accounts) = &self.accounts {
            let read = with_default_accounts(home, accounts);
            all.extend(read.iter().filter_map(Account::problem));
        }
        all
    }
}

fn default_folder(home: &Path, tool: Tool) -> Option<PathBuf> {
    match tool {
        Tool::Claude => Some(home.join(".claude")),
        Tool::Codex => Some(home.join(".codex")),
        Tool::OpenCode | Tool::OpenRouter => None,
    }
}

fn log_locations(tool: Tool) -> &'static [&'static str] {
    match tool {
        Tool::Claude => &["projects"],
        Tool::Codex => &["sessions", "archived_sessions", "state_5.sqlite"],
        Tool::OpenCode | Tool::OpenRouter => &[],
    }
}

fn full_path(home: &Path, folder: &str) -> Result<PathBuf, String> {
    let folder = folder.trim();
    if folder.is_empty() {
        return Err("Enter the folder of the account.".into());
    }
    let path = match folder.strip_prefix("~/") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(folder),
    };
    if !path.is_absolute() {
        return Err("Enter the full path of the folder. It can start with ~/.".into());
    }
    Ok(path.components().collect())
}

fn is_same_folder(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn is_the_default(folder: &Path, default: &Path) -> bool {
    folder == default || (!default.is_symlink() && is_same_folder(folder, default))
}

impl Account {
    pub fn new(home: &Path, tool: Tool, name: &str, folder: &str) -> Result<Account, String> {
        let mut account = Account::as_written(home, tool, name, folder)?;
        if !account.is_default
            && let Ok(real) = account.folder.canonicalize()
        {
            account.folder = real;
        }
        Ok(account)
    }

    fn as_written(home: &Path, tool: Tool, name: &str, folder: &str) -> Result<Account, String> {
        let default =
            default_folder(home, tool).ok_or("Only Claude and Codex can have several accounts.")?;
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err("Enter a name for the account, on one line.".into());
        }
        if name.chars().count() > MAX_NAME_CHARS {
            return Err(format!(
                "The name can have up to {MAX_NAME_CHARS} characters."
            ));
        }
        if name.starts_with('/') {
            return Err("The name cannot start with a slash.".into());
        }
        let folder = full_path(home, folder)?;
        let is_default = is_the_default(&folder, &default);
        if !is_default && name.eq_ignore_ascii_case(DEFAULT_NAME) {
            return Err(format!(
                "\"{DEFAULT_NAME}\" is kept for the default folder. Choose another name."
            ));
        }
        Ok(Account {
            tool,
            name: name.to_string(),
            folder: if is_default { default } else { folder },
            is_default,
        })
    }

    pub fn tool(&self) -> Tool {
        self.tool
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn is_default(&self) -> bool {
        self.is_default
    }

    pub fn has_logs(&self) -> bool {
        log_locations(self.tool)
            .iter()
            .any(|name| self.folder.join(name).exists())
    }

    pub fn problem(&self) -> Option<String> {
        let cannot_read = |path: &Path, e: std::io::Error| {
            format!(
                "Cannot read the {} account \"{}\": {}: {e}",
                self.tool.as_str(),
                self.name,
                path.display()
            )
        };
        if let Err(e) = std::fs::read_dir(&self.folder) {
            let is_unused_tool = self.is_default && e.kind() == ErrorKind::NotFound;
            return (!is_unused_tool).then(|| cannot_read(&self.folder, e));
        }
        log_locations(self.tool)
            .iter()
            .map(|name| self.folder.join(name))
            .filter(|path| !path.is_file())
            .find_map(|path| match std::fs::read_dir(&path) {
                Err(e) if e.kind() != ErrorKind::NotFound => Some(cannot_read(&path, e)),
                _ => None,
            })
    }

    pub(crate) fn id(&self) -> String {
        if self.is_default {
            String::new()
        } else {
            self.folder.to_string_lossy().into_owned()
        }
    }

    fn is_same_as(&self, other: &Account) -> bool {
        self.tool == other.tool
            && self.is_default == other.is_default
            && is_same_folder(&self.folder, &other.folder)
    }

    fn shares_name_with(&self, other: &Account) -> bool {
        self.tool == other.tool && self.name.to_lowercase() == other.name.to_lowercase()
    }
}

pub fn with_default_accounts(home: &Path, listed: &[Account]) -> Vec<Account> {
    let mut all = Vec::new();
    for tool in file_sources().iter().map(|source| source.tool()) {
        let Some(folder) = default_folder(home, tool) else {
            continue;
        };
        let named = listed.iter().find(|a| a.tool == tool && a.is_default);
        all.push(named.cloned().unwrap_or(Account {
            tool,
            name: DEFAULT_NAME.into(),
            folder,
            is_default: true,
        }));
        let others = listed.iter().filter(|a| a.tool == tool && !a.is_default);
        all.extend(others.cloned());
    }
    all
}

pub(crate) fn accounts_to_read(
    home: &Path,
    listed: &[Account],
    list_is_complete: bool,
) -> Vec<Account> {
    let mut all = with_default_accounts(home, listed);
    all.retain(|a| {
        let is_link = a.is_default && a.folder.is_symlink();
        let owner_is_listed = listed
            .iter()
            .any(|b| b.tool == a.tool && !b.is_default && is_same_folder(&a.folder, &b.folder));
        !is_link || (list_is_complete && !owner_is_listed)
    });
    all
}

pub(crate) fn label(accounts: &[Account], tool: &str, id: &str) -> String {
    let known = accounts
        .iter()
        .find(|a| a.tool.as_str() == tool && a.id() == id)
        .map(|a| a.name.as_str());
    let name = known.unwrap_or(if id.is_empty() { DEFAULT_NAME } else { id });
    format!("{tool} · {name}")
}

fn read_entry(home: &Path, entry: serde_json::Value) -> Result<Account, String> {
    let stored: StoredAccount = serde_json::from_value(entry).map_err(|e| e.to_string())?;
    let tool = [Tool::Claude, Tool::Codex]
        .into_iter()
        .find(|t| t.as_str().eq_ignore_ascii_case(&stored.tool))
        .ok_or_else(|| format!("\"{}\" is not a tool. Use Claude or Codex.", stored.tool))?;
    Account::as_written(home, tool, &stored.name, &stored.folder)
}

fn insert_new(accounts: &mut Vec<Account>, new: Account) -> Result<(), String> {
    if let Some(same) = accounts.iter().find(|a| a.is_same_as(&new)) {
        return Err(format!(
            "It has the same folder as \"{}\". Remove one of them.",
            same.name
        ));
    }
    insert(accounts, new)
}

fn read_file(data_dir: &Path, home: &Path) -> Result<(Vec<Account>, Vec<String>), String> {
    let path = data_dir.join(ACCOUNTS_FILE);
    let body = match std::fs::read_to_string(&path) {
        Ok(body) => body,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Default::default()),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    let stored: StoredAccounts<serde_json::Value> =
        serde_json::from_str(&body).map_err(|e| format!("Cannot use {}: {e}", path.display()))?;
    let mut accounts = Vec::new();
    let mut problems = Vec::new();
    for (i, entry) in stored.accounts.into_iter().enumerate() {
        let added = read_entry(home, entry).and_then(|account| insert_new(&mut accounts, account));
        if let Err(reason) = added {
            let number = i + 1;
            problems.push(format!(
                "Cannot use account {number} in {}: {reason}",
                path.display()
            ));
        }
    }
    Ok((accounts, problems))
}

pub fn load(data_dir: &Path, home: &Path) -> Result<Vec<Account>, String> {
    let (accounts, problems) = read_file(data_dir, home)?;
    match problems.into_iter().next() {
        Some(problem) => Err(problem),
        None => Ok(accounts),
    }
}

pub fn load_usable(data_dir: &Path, home: &Path) -> UsableAccounts {
    match read_file(data_dir, home) {
        Ok((accounts, file_problems)) => UsableAccounts {
            accounts: Some(accounts),
            file_problems,
        },
        Err(problem) => UsableAccounts {
            accounts: None,
            file_problems: vec![problem],
        },
    }
}

fn insert(accounts: &mut Vec<Account>, new: Account) -> Result<(), String> {
    let same = accounts.iter().position(|a| a.is_same_as(&new));
    let taken = accounts
        .iter()
        .enumerate()
        .any(|(i, a)| Some(i) != same && a.shares_name_with(&new));
    if taken {
        return Err(format!(
            "The name \"{}\" is taken. Choose another one.",
            new.name
        ));
    }
    match same {
        Some(i) => accounts[i].name = new.name,
        None => accounts.push(new),
    }
    Ok(())
}

fn save(data_dir: &Path, accounts: &[Account]) -> Result<(), String> {
    let stored = StoredAccounts {
        accounts: accounts
            .iter()
            .map(|a| StoredAccount {
                tool: a.tool.as_str().into(),
                name: a.name.clone(),
                folder: a.folder.to_string_lossy().into_owned(),
            })
            .collect(),
    };
    let listed_at = data_dir.join(ACCOUNTS_FILE);
    let path = listed_at.canonicalize().unwrap_or(listed_at);
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    let result = std::fs::create_dir_all(data_dir)
        .and_then(|()| write_private(&temp, &stored))
        .and_then(|()| std::fs::rename(&temp, &path));
    result.map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        format!("Cannot save {}: {e}", path.display())
    })
}

fn write_private(path: &Path, stored: &StoredAccounts<StoredAccount>) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    file.write_all(&serde_json::to_vec_pretty(stored)?)?;
    file.sync_all()
}

pub fn add(data_dir: &Path, home: &Path, account: Account) -> Result<(), String> {
    let mut accounts = load(data_dir, home)?;
    insert(&mut accounts, account)?;
    save(data_dir, &accounts)
}

pub fn remove(data_dir: &Path, home: &Path, tool: Tool, folder: &Path) -> Result<(), String> {
    let mut accounts = load(data_dir, home)?;
    accounts.retain(|a| a.tool != tool || a.folder != folder);
    save(data_dir, &accounts)
}
