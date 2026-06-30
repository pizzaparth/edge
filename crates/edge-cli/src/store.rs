//! Experiments on disk: one folder for each run, holding plain files.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use edge::lab::experiment::{Experiment, read, valid_id};
use edge::lab::ledger::{Entry, Past};
use edge::lab::report::render;
use edge::{Error, Result};

/// Name of the log inside the folder of experiments.
const LOG: &str = "ledger.jsonl";

pub struct Store {
    pub folder: PathBuf,
}

fn problem(path: &Path, e: std::io::Error) -> Error {
    Error::new(format!("Cannot use {}: {e}.", path.display()))
}

impl Store {
    fn path(&self, id: &str) -> Result<PathBuf> {
        // The id becomes part of a path, so nothing but the expected form is accepted.
        if !valid_id(id) {
            return Err(Error::new(format!("\"{id}\" is not an experiment id.")));
        }
        Ok(self.folder.join(id))
    }

    /// Write the experiment, its strategy, and its report. Returns the folder.
    pub fn save(&self, e: &Experiment) -> Result<PathBuf> {
        // The log comes first. If the rest fails, the attempt still counts.
        self.log(&Entry::of(e))?;
        let folder = self.path(&e.id)?;
        fs::create_dir_all(&folder).map_err(|x| problem(&folder, x))?;
        let json = serde_json::to_string(e).expect("plain data");
        for (name, text) in
            [("experiment.json", &json), ("strategy.edge", &e.source), ("report.html", &render(e)?)]
        {
            // Writing under a temporary name first means a crash cannot leave half a file.
            let (temporary, path) = (folder.join(format!("{name}.tmp")), folder.join(name));
            fs::write(&temporary, text)
                .and_then(|()| fs::rename(&temporary, &path))
                .map_err(|x| problem(&path, x))?;
        }
        Ok(folder)
    }

    /// Add a line to the log of attempts. Nothing ever removes one.
    pub fn log(&self, entry: &Entry) -> Result<()> {
        if self.lines().contains(entry) {
            return Ok(());
        }
        let path = self.folder.join(LOG);
        let line = format!("{}\n", serde_json::to_string(entry).expect("plain data"));
        fs::create_dir_all(&self.folder)
            .and_then(|()| OpenOptions::new().create(true).append(true).open(&path))
            .and_then(|mut f| f.write_all(line.as_bytes()))
            .map_err(|x| problem(&path, x))
    }

    /// Everything that was tried, oldest first. Experiments from before there was a log are
    /// included.
    pub fn ledger(&self) -> Vec<Entry> {
        let mut out = self.lines();
        for e in self.list() {
            let entry = Entry::of(&e);
            if !out.contains(&entry) {
                out.push(entry);
            }
        }
        out.sort_by(|a, b| a.created.cmp(&b.created));
        out
    }

    /// What the file of the log holds.
    fn lines(&self) -> Vec<Entry> {
        let text = fs::read_to_string(self.folder.join(LOG)).unwrap_or_default();
        let mut out: Vec<Entry> = vec![];
        for (i, line) in text.lines().enumerate() {
            match serde_json::from_str(line) {
                Ok(entry) => out.push(entry),
                Err(_) => eprintln!("Line {} of {LOG} is damaged and does not count.", i + 1),
            }
        }
        out
    }

    pub fn past(&self, market: &str) -> Past {
        Past::of(&self.ledger(), market)
    }

    /// All experiments, newest first.
    pub fn list(&self) -> Vec<Experiment> {
        let Ok(entries) = fs::read_dir(&self.folder) else { return vec![] };
        let mut out: Vec<Experiment> = vec![];
        for entry in entries.flatten() {
            let file = entry.path().join("experiment.json");
            if !entry.file_name().to_str().is_some_and(valid_id) || !file.exists() {
                continue;
            }
            match fs::read_to_string(&file).map_err(|e| problem(&file, e)).and_then(|t| read(&t)) {
                Ok(e) => out.push(e),
                Err(e) => eprintln!("Skipped {}. {e}", file.display()),
            }
        }
        out.sort_by(|a, b| b.created.cmp(&a.created));
        out
    }

    /// Find a run by the start of its id.
    pub fn find(&self, prefix: &str) -> Result<Experiment> {
        let mut found: Vec<Experiment> =
            self.list().into_iter().filter(|e| e.id.starts_with(prefix)).collect();
        match found.len() {
            1 => Ok(found.swap_remove(0)),
            0 => Err(Error::new(format!("No run starts with \"{prefix}\". See \"edge runs\"."))),
            _ => Err(Error::new(format!("More than one run starts with \"{prefix}\"."))),
        }
    }

    /// Remove an experiment. The log keeps its line, because what was learned is still known.
    pub fn remove(&self, id: &str) -> Result<()> {
        // Experiments from before there was a log do not have a line yet.
        if let Some(e) = self.list().iter().find(|e| e.id == id) {
            self.log(&Entry::of(e))?;
        }
        let path = self.path(id)?;
        if path.exists() {
            fs::remove_dir_all(&path).map_err(|e| problem(&path, e))
        } else {
            Ok(())
        }
    }
}
