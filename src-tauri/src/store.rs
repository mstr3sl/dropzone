use anyhow::{bail, Context, Result};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub const TEXT_LIMIT: usize = 1024 * 1024;
const BATCH_LIMIT: usize = 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub shortcut: String,
    pub appearance: String,
    pub transparency: bool,
    pub width: u32,
    pub position: String,
    pub edge_target: bool,
    pub dock_on_edge: bool,
    pub shake: bool,
    pub hide_empty: bool,
    pub always_on_top: bool,
    pub animate: bool,
    pub cleanup_days: u32,
    pub startup: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            shortcut: "CommandOrControl+Shift+Space".into(),
            appearance: "dark".into(),
            transparency: true,
            width: 360,
            position: "right".into(),
            edge_target: false,
            dock_on_edge: true,
            shake: false,
            hide_empty: false,
            always_on_top: true,
            animate: true,
            cleanup_days: 0,
            startup: false,
        }
    }
}
impl Settings {
    pub fn validate(&self) -> Result<()> {
        if !["light", "dark", "system"].contains(&self.appearance.as_str())
            || !["left", "right", "center"].contains(&self.position.as_str())
            || !(300..=520).contains(&self.width)
            || self.cleanup_days > 365
            || self.shortcut.len() > 100
        {
            bail!("Choose supported shelf settings.");
        }
        Ok(())
    }
}

#[derive(Clone, Serialize)]
pub struct Shelf {
    pub id: String,
    pub name: String,
    #[serde(skip)]
    pub position: Option<(i32, i32)>,
}
#[derive(Clone, Debug, Serialize)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub value: String,
    pub bytes: Option<u64>,
    pub missing: bool,
    pub managed: bool,
}
impl Item {
    pub fn path(&self) -> Option<&Path> {
        (self.kind != "text" && self.kind != "url").then(|| Path::new(&self.value))
    }
}
pub struct Store {
    db: Mutex<Connection>,
    assets: PathBuf,
}

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}
fn id() -> String {
    Uuid::new_v4().simple().to_string()
}

impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        let assets = root.join("items");
        fs::create_dir_all(&assets)?;
        let db = Connection::open(root.join("dropzone.sqlite3"))?;
        db.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS shelves(id TEXT PRIMARY KEY, name TEXT NOT NULL, x INTEGER, y INTEGER);
             CREATE TABLE IF NOT EXISTS items(id TEXT PRIMARY KEY, shelf TEXT NOT NULL REFERENCES shelves(id) ON DELETE CASCADE,
                 kind TEXT NOT NULL, title TEXT NOT NULL, value TEXT NOT NULL, bytes INTEGER, added INTEGER NOT NULL, managed INTEGER NOT NULL DEFAULT 0);
             CREATE INDEX IF NOT EXISTS items_shelf ON items(shelf);
             CREATE TABLE IF NOT EXISTS preferences(id INTEGER PRIMARY KEY CHECK(id=1), data TEXT NOT NULL);",
        )?;
        let collation = if cfg!(target_os = "windows") {
            "NOCASE"
        } else {
            "BINARY"
        };
        db.execute_batch(&format!(
            "BEGIN IMMEDIATE;
             DELETE FROM items WHERE kind IN ('file','folder','image') AND rowid NOT IN (
                 SELECT MIN(rowid) FROM items WHERE kind IN ('file','folder','image')
                 GROUP BY shelf, value COLLATE {collation}
             );
             CREATE UNIQUE INDEX IF NOT EXISTS shelf_file_reference ON items(shelf, value COLLATE {collation})
                 WHERE kind IN ('file','folder','image');
             COMMIT;"
        ))?;
        Ok(Self {
            db: Mutex::new(db),
            assets,
        })
    }
    fn db(&self) -> Result<MutexGuard<'_, Connection>> {
        self.db
            .lock()
            .map_err(|_| anyhow::anyhow!("Storage is unavailable. Restart Dropzone."))
    }
    pub fn settings(&self) -> Result<Settings> {
        use rusqlite::OptionalExtension;
        let raw: Option<String> = self
            .db()?
            .query_row("SELECT data FROM preferences WHERE id=1", [], |r| r.get(0))
            .optional()?;
        Ok(raw
            .map(|data| serde_json::from_str(&data))
            .transpose()?
            .unwrap_or_default())
    }
    pub fn save_settings(&self, settings: &Settings) -> Result<()> {
        settings.validate()?;
        self.db()?.execute(
            "INSERT INTO preferences VALUES(1,?1) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
            [serde_json::to_string(settings)?],
        )?;
        Ok(())
    }
    pub fn shelves(&self) -> Result<Vec<Shelf>> {
        let db = self.db()?;
        let mut stmt = db.prepare("SELECT id,name,x,y FROM shelves ORDER BY rowid")?;
        let rows = stmt.query_map([], |r| {
            Ok(Shelf {
                id: r.get(0)?,
                name: r.get(1)?,
                position: r.get::<_, Option<i32>>(2)?.zip(r.get(3)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn create_shelf(&self) -> Result<Shelf> {
        let db = self.db()?;
        let mut names = db.prepare("SELECT name FROM shelves")?;
        let names = names
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let name = (1..)
            .map(|n| {
                if n == 1 {
                    "Shelf".into()
                } else {
                    format!("Shelf {n}")
                }
            })
            .find(|name| !names.contains(name))
            .context("No shelf name available")?;
        let shelf = Shelf {
            id: id(),
            name,
            position: None,
        };
        db.execute(
            "INSERT INTO shelves(id,name) VALUES(?1,?2)",
            params![shelf.id, shelf.name],
        )?;
        Ok(shelf)
    }
    pub fn rename(&self, shelf: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 48 {
            bail!("Use a shelf name of 1–48 characters.");
        }
        self.db()?.execute(
            "UPDATE shelves SET name=?1 WHERE id=?2",
            params![name, shelf],
        )?;
        Ok(())
    }
    pub fn position(&self, shelf: &str, x: i32, y: i32) -> Result<()> {
        self.db()?.execute(
            "UPDATE shelves SET x=?1,y=?2 WHERE id=?3",
            params![x, y, shelf],
        )?;
        Ok(())
    }
    fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
        Ok(Item {
            id: r.get(0)?,
            kind: r.get(1)?,
            title: r.get(2)?,
            value: r.get(3)?,
            bytes: r
                .get::<_, Option<i64>>(4)?
                .and_then(|size| size.try_into().ok()),
            managed: r.get(5)?,
            missing: false,
        })
    }
    pub fn items(&self, shelf: &str) -> Result<Vec<Item>> {
        let mut items: Vec<Item> = {
            let db = self.db()?;
            let mut stmt = db.prepare("SELECT id,kind,title,value,bytes,managed FROM items WHERE shelf=?1 ORDER BY rowid DESC")?;
            let rows = stmt.query_map([shelf], Self::row)?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        for item in &mut items {
            if let Some(path) = item.path() {
                match fs::metadata(path) {
                    Ok(meta) if meta.is_file() => item.bytes = Some(meta.len()),
                    Ok(meta) if meta.is_dir() => item.bytes = None,
                    _ => item.missing = true,
                }
            }
        }
        Ok(items)
    }
    pub fn item(&self, item: &str) -> Result<Item> {
        self.db()?
            .query_row(
                "SELECT id,kind,title,value,bytes,managed FROM items WHERE id=?1",
                [item],
                Self::row,
            )
            .context("This item is no longer on a shelf.")
    }
    pub fn add_paths(&self, shelf: &str, paths: Vec<PathBuf>) -> Result<usize> {
        if paths.len() > BATCH_LIMIT {
            bail!("Drop up to {BATCH_LIMIT} paths at a time.");
        }
        let mut items = Vec::new();
        let total = paths.len();
        for path in paths {
            if !path.is_absolute() {
                continue;
            }
            let Some(value) = path.to_str() else { continue };
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file() && !meta.is_dir() {
                continue;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let kind = if meta.is_dir() {
                "folder"
            } else if is_image(&ext) {
                "image"
            } else {
                "file"
            };
            let title = path
                .file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| value.into());
            items.push(Item {
                id: id(),
                kind: kind.into(),
                title,
                value: value.into(),
                bytes: meta.is_file().then_some(meta.len()),
                managed: false,
                missing: false,
            });
        }
        if items.is_empty() && total > 0 {
            bail!("No readable files or folders were found in this drop.");
        }
        let mut db = self.db()?;
        let tx = db.transaction()?;
        let mut inserted = 0;
        for item in &items {
            let path = Path::new(&item.value);
            if path.parent() == Some(self.assets.as_path()) {
                let source = path.file_stem().and_then(|stem| stem.to_str());
                let already_on_shelf: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM items WHERE shelf=?1 AND id=?2)",
                    params![shelf, source],
                    |row| row.get(0),
                )?;
                if already_on_shelf {
                    continue;
                }
            }
            inserted += Self::insert(&tx, shelf, item)?;
        }
        tx.commit()?;
        Ok(inserted)
    }
    fn insert(db: &Connection, shelf: &str, item: &Item) -> Result<usize> {
        Ok(db.execute("INSERT INTO items(id,shelf,kind,title,value,bytes,managed,added) VALUES(?1,?2,?3,?4,?5,?6,?7,?8) ON CONFLICT DO NOTHING",
            params![item.id,shelf,item.kind,item.title,item.value,item.bytes.and_then(|size| i64::try_from(size).ok()),item.managed,now()])?)
    }
    pub fn add_text(&self, shelf: &str, value: String) -> Result<()> {
        if value.trim().is_empty() || value.len() > TEXT_LIMIT {
            bail!("Use non-empty text under 1 MiB.");
        }
        let trimmed = value.trim();
        let web = url::Url::parse(trimmed).ok().filter(|url| {
            matches!(url.scheme(), "http" | "https") && !trimmed.contains(char::is_whitespace)
        });
        let (kind, title) = match web {
            Some(url) => ("url", url.host_str().unwrap_or(trimmed).to_owned()),
            None => (
                "text",
                trimmed
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(65)
                    .collect(),
            ),
        };
        let db = self.db()?;
        Self::insert(
            &db,
            shelf,
            &Item {
                id: id(),
                kind: kind.into(),
                title,
                bytes: Some(value.len() as u64),
                value,
                managed: false,
                missing: false,
            },
        )?;
        Ok(())
    }
    pub fn add_image(&self, shelf: &str, image: image::RgbaImage) -> Result<()> {
        let item_id = id();
        let path = self.assets.join(format!("{item_id}.png"));
        let db = self.db()?;
        let result = (|| {
            image.save(&path)?;
            Self::insert(
                &db,
                shelf,
                &Item {
                    id: item_id,
                    kind: "image".into(),
                    title: "Clipboard image.png".into(),
                    value: path
                        .to_str()
                        .context("The storage path cannot be represented as text.")?
                        .into(),
                    bytes: Some(fs::metadata(&path)?.len()),
                    managed: true,
                    missing: false,
                },
            )
        })();
        if result.is_err() {
            let _ = fs::remove_file(path);
        }
        result.map(|_| ())
    }
    pub fn export_text(&self, item: &Item) -> Result<PathBuf> {
        let ext = if item.kind == "url" { "url" } else { "txt" };
        let path = self.assets.join(format!("{}.{ext}", item.id));
        let _db = self.db()?;
        let content = if item.kind == "url" {
            format!(
                "[InternetShortcut]\r\nURL={}\r\n",
                url::Url::parse(item.value.trim())?
            )
        } else {
            item.value.clone()
        };
        fs::write(&path, content)?;
        Ok(path)
    }
    pub fn remove(&self, shelf: &str, ids: &[String]) -> Result<()> {
        let mut db = self.db()?;
        let tx = db.transaction()?;
        for id in ids {
            tx.execute(
                "DELETE FROM items WHERE shelf=?1 AND id=?2",
                params![shelf, id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
    pub fn delete_shelf(&self, shelf: &str) -> Result<()> {
        self.db()?
            .execute("DELETE FROM shelves WHERE id=?1", [shelf])?;
        Ok(())
    }
    pub fn expire(&self, days: u32) -> Result<usize> {
        if days == 0 {
            return Ok(0);
        }
        Ok(self.db()?.execute(
            "DELETE FROM items WHERE added < ?1",
            [now() - i64::from(days) * 86_400],
        )?)
    }
    pub fn storage_bytes(&self) -> Result<u64> {
        Ok(fs::read_dir(&self.assets)?
            .flatten()
            .filter_map(|entry| entry.metadata().ok())
            .map(|m| m.len())
            .sum())
    }
    pub fn reclaim(&self) -> Result<usize> {
        let db = self.db()?;
        let mut count = 0;
        for entry in fs::read_dir(&self.assets)? {
            let entry = entry?;
            let path = entry.path();
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.len() != 32 || Uuid::parse_str(stem).is_err() || !entry.file_type()?.is_file() {
                continue;
            }
            let exists: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM items WHERE id=?1 OR (kind IN ('file','folder','image') AND value=?2))",
                params![stem, path.to_str()],
                |r| r.get(0),
            )?;
            if !exists {
                fs::remove_file(path)?;
                count += 1;
            }
        }
        Ok(count)
    }
}
pub fn is_image(ext: &str) -> bool {
    matches!(ext, "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_survive_restart_and_cleanup_never_removes_originals() -> Result<()> {
        let root = std::env::temp_dir().join(id());
        fs::create_dir_all(&root)?;
        let file = root.join("original.pdf");
        fs::write(&file, b"content")?;
        let store = Store::open(&root)?;
        let shelf = store.create_shelf()?;
        let other = store.create_shelf()?;
        store.add_paths(&shelf.id, vec![file.clone(), root.clone()])?;
        store.add_text(&shelf.id, "https://example.com/reference".into())?;
        store.position(&shelf.id, -60, 20)?;
        drop(store);
        let store = Store::open(&root)?;
        assert_eq!(store.shelves()?[0].position, Some((-60, 20)));
        let items = store.items(&shelf.id)?;
        assert_eq!(items[0].kind, "url");
        assert_eq!(items[1].kind, "folder");
        assert_eq!(items[2].bytes, Some(7));
        assert!(store.items(&other.id)?.is_empty());
        store.export_text(&items[0])?;
        store.reclaim()?;
        assert!(store.storage_bytes()? > 0);
        fs::rename(&file, root.join("relocated.pdf"))?;
        assert!(store.items(&shelf.id)?[2].missing);
        store.delete_shelf(&shelf.id)?;
        assert_eq!(store.reclaim()?, 1);
        assert_eq!(fs::read(root.join("relocated.pdf"))?, b"content");
        drop(store);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn returning_a_drag_keeps_one_entry_per_shelf() -> Result<()> {
        let root = std::env::temp_dir().join(id());
        let store = Store::open(&root)?;
        let shelf = store.create_shelf()?;
        let other = store.create_shelf()?;
        let file = root.join("sample.txt");
        fs::write(&file, "example")?;
        assert_eq!(
            store.add_paths(&shelf.id, vec![file.clone(), file.clone()])?,
            1
        );
        assert_eq!(store.add_paths(&shelf.id, vec![file.clone()])?, 0);
        assert_eq!(store.add_paths(&other.id, vec![file])?, 1);
        store.add_text(&shelf.id, "A short note".into())?;
        let note = store.items(&shelf.id)?.remove(0);
        let exported = store.export_text(&note)?;
        assert_eq!(store.add_paths(&shelf.id, vec![exported.clone()])?, 0);
        assert_eq!(store.add_paths(&other.id, vec![exported.clone()])?, 1);
        assert_eq!(store.items(&shelf.id)?.len(), 2);
        store.remove(&shelf.id, &[note.id])?;
        assert_eq!(store.reclaim()?, 0);
        assert!(exported.exists());
        drop(store);
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn invalid_imports_and_settings_are_rejected() -> Result<()> {
        let root = std::env::temp_dir().join(id());
        let store = Store::open(&root)?;
        let shelf = store.create_shelf()?;
        assert!(store
            .add_paths(&shelf.id, vec![PathBuf::from("relative.txt")])
            .is_err());
        assert!(store.add_text(&shelf.id, " ".into()).is_err());
        assert!(store
            .add_text(&shelf.id, "a".repeat(TEXT_LIMIT + 1))
            .is_err());
        store.add_text(&shelf.id, "file:///private/file".into())?;
        assert_eq!(store.items(&shelf.id)?[0].kind, "text");
        let mut settings = Settings {
            width: 100,
            ..Settings::default()
        };
        assert!(store.save_settings(&settings).is_err());
        settings.width = 400;
        store.save_settings(&settings)?;
        assert_eq!(store.settings()?.width, 400);
        drop(store);
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
