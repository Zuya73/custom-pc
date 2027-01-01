use super::*;
fn group(path: &Path) -> &str {
    if !path.is_absolute() {
        return "Параметры Windows";
    }
    match path
        .parent()
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
    {
        Some(dir) if !dir.eq_ignore_ascii_case("Programs") => dir,
        _ => "Программы",
    }
}
impl Launcher {
    pub(super) fn copy_answer(&mut self) {
        if let Some(a) = self.answer.as_mut() {
            if let Some(v) = a.value.as_deref() {
                let ok = calc::copy(v, self.owner);
                let note = if ok {
                    "Скопировано"
                } else {
                    "Не удалось скопировать"
                };
                a.info = format!(
                    "{}  •  {note}",
                    a.info.split("  •  ").next().unwrap_or_default()
                );
                self.dirty = true;
            }
        }
    }
    pub(super) fn switch_folders(&mut self) {
        self.custom = collections::Collections::read();
        self.view = match &self.view {
            View::Folders => View::All,
            View::All | View::Folder(_) => View::Folders,
        };
        self.filter()
    }
    pub(super) fn filter(&mut self) {
        // Old hit regions may point at a different shortcut after re-indexing.
        self.release();
        self.hits.clear();
        if self.commands() {
            self.filter_commands();
            return;
        }
        self.answer = self.tool.eval(&self.query);
        if self.answer.is_some() {
            self.results.clear();
            self.dirty = true;
            self.selected = 0;
            self.failed = false;
            return;
        }
        if self.query.is_empty() && matches!(self.view, View::Folders) {
            let mut groups = std::collections::BTreeMap::new();
            for entry in &self.entries {
                *groups
                    .entry(group(&entry.path).to_owned())
                    .or_insert(0usize) += 1;
                if let Some(name) = self.custom.find(&entry.path) {
                    *groups
                        .entry(format!("{}{name}", collections::PREFIX))
                        .or_insert(0usize) += 1;
                }
            }
            self.folders = groups.into_iter().collect();
            self.folders
                .sort_by_key(|(name, _)| !name.starts_with(collections::PREFIX));
            self.results = (0..self.folders.len()).collect();
            self.selected = 0;
            self.failed = false;
            self.dirty = true;
            return;
        }
        let q = self.query.trim().to_lowercase();
        let other = lookup::alternate(&q);
        let mut matches: Vec<_> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                !self.query.is_empty()
                    || match &self.view {
                        View::Folder(dir) => {
                            if let Some(name) = dir.strip_prefix(collections::PREFIX) {
                                self.custom.find(&e.path) == Some(name)
                            } else {
                                dir == group(&e.path)
                            }
                        }
                        _ => true,
                    }
            })
            .filter_map(|(i, e)| lookup::score(&e.folded, &q, other.as_deref()).map(|r| (r, i)))
            .collect();
        matches.sort_by_key(|&(priority, idx)| {
            let recent = if q.is_empty() {
                self.recent
                    .iter()
                    .position(|p| *p == self.entries[idx].path)
            } else {
                None
            };
            (priority, recent.unwrap_or(usize::MAX), idx)
        });
        self.results = matches.into_iter().map(|(_, i)| i).collect();
        self.selected = 0;
        self.failed = false;
        self.dirty = true;
    }
    pub(super) fn per_page(&self) -> usize {
        if self.query.is_empty() {
            12
        } else {
            18
        }
    }
    pub(super) fn page(&mut self, delta: i32) {
        let n = self.per_page();
        let pages = self.results.len().div_ceil(n).max(1);
        let current = self.selected / n;
        let next = current.saturating_add_signed(delta as isize).min(pages - 1);
        if current != next {
            self.selected = next * n;
            // Until the new page is painted, old hit boxes target other apps.
            self.release();
            self.hits.clear();
            self.dirty = true;
        }
    }
    pub(super) fn collect_recent(&mut self) {
        self.recent_jobs.retain(|job| {
            match job.try_recv() {
                Ok(path) => {
                    self.recent.retain(|p| *p != path);
                    self.recent.insert(0, path);
                    self.recent.truncate(4);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => return true,
                Err(_) => {}
            }
            false
        });
    }

    pub(super) fn launch(&mut self, i: usize) -> bool {
        let Some(&j) = self.results.get(i) else {
            return false;
        };
        if self.commands() {
            return self.run_command(j);
        }
        if self.query.is_empty() && matches!(self.view, View::Folders) {
            self.view = View::Folder(self.folders[j].0.clone());
            self.filter();
            return false;
        }
        let path = &self.entries[j].path;
        self.failed = if self.history {
            if let Some(job) = dock_apps::launch::open_recorded(path) {
                self.recent_jobs.push(job);
                false
            } else {
                true
            }
        } else {
            !dock_apps::launch::open(path)
        };
        self.dirty = true;
        !self.failed
    }
}
