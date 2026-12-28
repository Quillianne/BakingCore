//! What the app does, whatever the interface looks like.

use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use bakingcore::{
    Core, GameAddress, SubscribeOptions, Subscription,
    model::{GameState, SourceId},
};
use bakingcore_api::names::Name;
use bakingcore_host::{Host, HostOptions};
use bakingcore_simulator::{BUILT_IN, Options, Program, Scenario, Simulator};
use tokio::sync::{RwLock, watch};

use crate::{
    game::{self, Installation},
    journal::Journal,
    problem::{Code, Problem},
    settings::Settings,
    view::{Overview, PluginView, Simulation},
};

pub struct Backend {
    pub core: Core,
    pub journal: Journal,
    /// Counts what may change the list of plugins.
    pub plugin_changes: watch::Sender<u64>,
    options: HostOptions,
    /// Written only to start and stop.
    host: RwLock<Result<Host, Problem>>,
    settings: Mutex<Settings>,
    /// Held while the followed game changes, so that two changes never mix.
    simulator: tokio::sync::Mutex<Option<(Simulator, Simulation)>>,
}

impl Backend {
    pub fn new(data_folder: PathBuf, journal: Journal) -> Self {
        Self::with(HostOptions::new(data_folder), journal)
    }

    fn with(options: HostOptions, journal: Journal) -> Self {
        let settings = Settings::read(&settings_file(&options));
        Self {
            core: Core::new(),
            journal,
            plugin_changes: watch::Sender::default(),
            options,
            host: RwLock::new(Err(Problem::new(Code::NotStarted, "the app is starting"))),
            settings: Mutex::new(settings),
            simulator: tokio::sync::Mutex::default(),
        }
    }

    /// Follows the game and starts the plugins. Can be tried again when it
    /// failed.
    pub async fn start(&self) {
        if self.core.active().is_none() {
            self.follow(game::address(self.settings().game_folder.as_deref()));
        }
        let mut host = self.host.write().await;
        if host.is_ok() {
            return;
        }
        *host = Host::start(self.core.clone(), self.options.clone())
            .await
            .map_err(Problem::from);
        match &*host {
            Ok(host) => self.forward_plugin_changes(host),
            Err(problem) => tracing::error!(detail = problem.detail, "plugins cannot start"),
        }
    }

    pub async fn stop(&self) {
        let stopped = Err(Problem::new(Code::NotStarted, "the app is closing"));
        let host = std::mem::replace(&mut *self.host.write().await, stopped);
        if let Ok(host) = host {
            host.stop().await;
        }
    }

    pub async fn overview(&self) -> Overview {
        Overview {
            version: env!("CARGO_PKG_VERSION").into(),
            system: std::env::consts::OS.into(),
            problem: self.host.read().await.as_ref().err().cloned(),
            settings: self.settings(),
            game: self.game(),
            simulation: self.simulation().await,
            scenarios: BUILT_IN.map(String::from).into(),
            plugins: self.plugins().await,
            journal: self.journal.after(0),
        }
    }

    pub fn settings(&self) -> Settings {
        self.lock_settings().clone()
    }

    fn lock_settings(&self) -> MutexGuard<'_, Settings> {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn save_settings(&self, settings: Settings) -> Result<(), Problem> {
        settings.write(&settings_file(&self.options))?;
        *self.lock_settings() = settings;
        Ok(())
    }

    /// Runs an action on the host, provided it started.
    pub async fn host<T>(
        &self,
        action: impl AsyncFnOnce(&Host) -> Result<T, bakingcore_host::HostError>,
    ) -> Result<T, Problem> {
        match &*self.host.read().await {
            Ok(host) => Ok(action(host).await?),
            Err(problem) => Err(problem.clone()),
        }
    }

    pub async fn plugins(&self) -> Vec<PluginView> {
        match &*self.host.read().await {
            Ok(host) => host.plugins().into_iter().map(PluginView::from).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub async fn plugin_folder(&self, plugin: &Name) -> Option<PathBuf> {
        let host = self.host.read().await;
        let plugins = host.as_ref().ok()?.plugins();
        plugins
            .into_iter()
            .find(|other| other.manifest.id == *plugin)
            .map(|plugin| plugin.folder)
    }

    pub fn game(&self) -> GameState {
        let state = self.core.state(&SourceId::local());
        state.map(|state| (*state).clone()).unwrap_or_default()
    }

    pub fn follow_updates(&self, options: SubscribeOptions) -> Subscription {
        self.core.subscribe(options)
    }

    pub async fn simulation(&self) -> Option<Simulation> {
        let simulator = self.simulator.lock().await;
        simulator.as_ref().map(|(_, simulation)| simulation.clone())
    }

    /// Plugins follow a simulated match instead of the game.
    pub async fn start_simulation(&self, simulation: Simulation) -> Result<(), Problem> {
        let mut current = self.simulator.lock().await;
        let scenario = Scenario::built_in(&simulation.scenario)
            .ok_or_else(|| Problem::new(Code::Other, "there is no such scenario"))?;
        let options = Options {
            tcp_port: 0,
            websocket_port: 0,
            speed: simulation.speed,
            repeat: true,
            wait_for_client: true,
            ..Options::default()
        };
        let simulator = Simulator::start(Program::Scenario(scenario), options).await?;
        self.follow(GameAddress {
            websocket_port: Some(simulator.websocket_port()),
            tcp_port: Some(simulator.tcp_port()),
            ..GameAddress::default()
        });
        *current = Some((simulator, simulation));
        Ok(())
    }

    /// Goes back to the real game.
    pub async fn stop_simulation(&self) {
        if self.simulator.lock().await.take().is_some() {
            self.follow(game::address(self.settings().game_folder.as_deref()));
        }
    }

    pub fn installations(&self) -> Vec<Installation> {
        game::installations(self.settings().game_folder.as_deref())
    }

    /// Remembers a folder that the app does not find by itself.
    pub fn set_game_folder(&self, folder: PathBuf) -> Result<(), Problem> {
        bakingcore::game_config::GameConfig::open(&folder)?;
        let settings = Settings {
            game_folder: Some(folder),
            ..self.settings()
        };
        self.save_settings(settings)
    }

    /// Changes the file of an installation, then connects with the ports it
    /// gives. Only accepts a folder that the user was shown.
    pub async fn change_game<T>(
        &self,
        folder: &Path,
        change: impl FnOnce(&Path) -> Result<T, Problem>,
    ) -> Result<T, Problem> {
        let known = self.installations();
        if !known
            .iter()
            .any(|installation| installation.folder == folder)
        {
            return Err(Problem::new(Code::NotTheGame, folder.display()));
        }
        let simulator = self.simulator.lock().await;
        let result = change(folder)?;
        if simulator.is_none() {
            self.follow(game::address(self.settings().game_folder.as_deref()));
        }
        Ok(result)
    }

    /// Plugins see a single game, wherever it comes from.
    fn follow(&self, address: GameAddress) {
        self.core.unfollow(&SourceId::local());
        if let Err(error) = self.core.follow(SourceId::local(), address) {
            tracing::error!(%error, "the game cannot be followed");
        }
    }

    fn forward_plugin_changes(&self, host: &Host) {
        let mut changes = host.changes();
        let sender = self.plugin_changes.clone();
        sender.send_modify(|count| *count += 1);
        // Ends with the host.
        tokio::spawn(async move {
            while changes.changed().await.is_ok() {
                sender.send_modify(|count| *count += 1);
            }
        });
    }
}

fn settings_file(options: &HostOptions) -> PathBuf {
    options.data_folder.join("settings.json")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bakingcore::{Update, model::Connection};
    use tokio::time::timeout;

    use super::*;
    use crate::view::StatusView;

    fn backend(folder: &Path) -> Backend {
        let options = HostOptions {
            port: 0,
            ..HostOptions::new(folder)
        };
        Backend::with(options, Journal::default())
    }

    /// Waits until the followed game is connected, with a match or not.
    async fn wait_for(backend: &Backend, connection: Connection) {
        let mut updates = backend.follow_updates(SubscribeOptions::default());
        let wait = async {
            while let Some(update) = updates.next().await {
                if matches!(update, Update::State { state, .. } if state.connection == connection) {
                    return;
                }
            }
        };
        timeout(Duration::from_secs(10), wait).await.unwrap();
    }

    #[tokio::test]
    async fn goes_from_the_game_to_a_simulation_and_back() {
        let folder = tempfile::tempdir().unwrap();
        let backend = backend(folder.path());
        backend.start().await;
        assert!(backend.overview().await.problem.is_none());

        let mut simulation = Simulation {
            scenario: "player".into(),
            speed: 10.0,
        };
        backend.start_simulation(simulation.clone()).await.unwrap();
        wait_for(&backend, Connection::Connected).await;
        // Another one takes its place.
        simulation.scenario = "spectator".into();
        backend.start_simulation(simulation.clone()).await.unwrap();
        wait_for(&backend, Connection::Connected).await;
        assert_eq!(backend.simulation().await, Some(simulation));

        backend.stop_simulation().await;
        assert_eq!(backend.game(), GameState::default());
        assert_eq!(backend.simulation().await, None);
        backend.stop().await;
    }

    #[tokio::test]
    async fn starts_later_if_the_port_is_taken() {
        let folder = tempfile::tempdir().unwrap();
        let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let options = HostOptions {
            port: taken.local_addr().unwrap().port(),
            ..HostOptions::new(folder.path())
        };
        let backend = Backend::with(options, Journal::default());
        backend.start().await;
        let problem = backend.overview().await.problem.unwrap();
        assert_eq!(problem.code, Code::PortInUse);

        drop(taken);
        backend.start().await;
        assert!(backend.overview().await.problem.is_none());
        backend.stop().await;
    }

    #[tokio::test]
    async fn shows_plugins_and_why_they_do_not_run() {
        let folder = tempfile::tempdir().unwrap();
        let backend = backend(folder.path());
        let mut changes = backend.plugin_changes.subscribe();
        backend.start().await;
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/goal-overlay");
        backend
            .host(async |host| host.install(&example).await)
            .await
            .unwrap();
        changes.changed().await.unwrap();

        let plugins = backend.plugins().await;
        assert_eq!(plugins[0].details.id, "example.goal-overlay");
        assert_eq!(plugins[0].details.pages.len(), 2);
        assert!(matches!(
            &plugins[0].status,
            StatusView::Missing { contract, .. } if contract == "example.goals"
        ));
        backend.stop().await;
    }

    #[tokio::test]
    async fn only_changes_the_game_it_has_shown() {
        let data = tempfile::tempdir().unwrap();
        let game = tempfile::tempdir().unwrap();
        let backend = backend(data.path());
        assert!(backend.set_game_folder(game.path().into()).is_err());
        let refused = backend.change_game(game.path(), game::enable).await;
        assert_eq!(refused.unwrap_err().code, Code::NotTheGame);

        let config = game.path().join("TAGame").join("Config");
        std::fs::create_dir_all(&config).unwrap();
        let original =
            "[TAGame.MatchStatsExporter_TA]\nPort=5001\nWebPort=5002\nPacketSendRate=0\n";
        std::fs::write(config.join("TAStatsAPI.ini"), original).unwrap();
        backend.set_game_folder(game.path().into()).unwrap();
        assert!(
            backend
                .change_game(game.path(), game::enable)
                .await
                .unwrap()
        );
        let shown = backend.installations();
        let shown = shown.iter().find(|i| i.folder == game.path()).unwrap();
        assert!(shown.enabled && shown.has_backup);
        assert_eq!(game::address(Some(game.path())).websocket_port, Some(5002));
    }
}
