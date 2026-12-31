use std::{
    error::Error,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError, mpsc},
};

use tauri::{AppHandle, Emitter, Manager};
use tinybinder_core::{
    CoreError, Hub,
    config::Config,
    watch::{Watch, watch},
};

pub struct AppState {
    pub hub: Arc<Hub>,
    pub config_path: PathBuf,
    /// Message about an unreadable configuration file or a failed scan.
    pub problem: Arc<Mutex<Option<String>>>,
    watch: Mutex<Option<Watch>>,
    changes: mpsc::Sender<()>,
}

impl AppState {
    /// Loads the configuration, registers the state and scans in the background.
    pub fn start(app: &AppHandle) -> Result<(), Box<dyn Error>> {
        let config_path = app.path().app_config_dir()?.join("config.toml");
        let (mut config, problem) = Config::load(&config_path);
        if !config_path.exists() {
            config = Config::default(); // no folders until the user adds one
            config.save(&config_path)?;
        }
        let hub = Arc::new(Hub::new(app.path().app_data_dir()?.join("history"))?);
        let problem = Arc::new(Mutex::new(problem));
        let (changes, incoming) = mpsc::channel::<()>();
        // Registered before the scan thread starts, so it can always start watching.
        app.manage(Self {
            hub: Arc::clone(&hub),
            config_path,
            problem: Arc::clone(&problem),
            watch: Mutex::new(None),
            changes,
        });
        let app = app.clone();
        std::thread::spawn(move || {
            let report = |result: Result<Vec<tinybinder_core::DocId>, CoreError>| {
                let ids = result.unwrap_or_else(|e| {
                    *problem.lock().unwrap_or_else(PoisonError::into_inner) = Some(e.to_string());
                    Vec::new()
                });
                // Nothing to do if the window is already gone.
                let _ = app.emit("doc-changed", ids);
            };
            report(hub.reload(config));
            if let Some(state) = app.try_state::<AppState>() {
                state.rewatch();
            }
            while incoming.recv().is_ok() {
                while incoming.try_recv().is_ok() {}
                report(hub.refresh());
            }
        });
        Ok(())
    }

    /// Watches the current folders.
    pub fn rewatch(&self) {
        let changes = self.changes.clone();
        // Folders of single files are watched too.
        let mut folders = self.hub.roots();
        for file in &self.hub.config().files {
            if let Some(dir) = file.parent()
                && folders.iter().all(|f| !dir.starts_with(f))
            {
                folders.push(dir.to_path_buf());
            }
        }
        let result = watch(&folders, move || {
            // The receiver only closes when the app exits.
            let _ = changes.send(());
        });
        let mut slot = self.watch.lock().unwrap_or_else(PoisonError::into_inner);
        match result {
            Ok(w) => *slot = Some(w),
            Err(e) => {
                *self.problem.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(format!("live reload unavailable: {e}"));
            }
        }
    }
}
