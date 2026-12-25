use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use discord_rich_presence::activity::{Activity, Assets, Button, Timestamps};
use discord_rich_presence::{DiscordIpc, DiscordIpcClient};

use oneclient_common::constants::DISCORD_CLIENT_ID;

const RECONNECT_BACKOFF: Duration = Duration::from_secs(60);

const IDLE_POLL: Duration = Duration::from_secs(3600);
const PLAYING_POLL: Duration = Duration::from_secs(3);

const LARGE_IMAGE: &str = "krylo";
const WEBSITE_URL: &str = "https://www.krims-code.net/projects/kryloclient";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcStrings {
    pub idle_details: String,
    pub playing_details: String,
    pub idle_state: String,
    pub website_button: String,
}

/// Shown until the app pushes its locale
impl Default for RpcStrings {
    fn default() -> Self {
        Self {
            idle_details: "Idle".into(),
            playing_details: "Playing Minecraft".into(),
            idle_state: "In the launcher".into(),
            website_button: "Website".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Presence {
    #[default]
    Idle,
    Playing {
        cluster: String,
        mc_version: String,
    },
}

enum Command {
    SetPresence(Presence),
    SetStrings(RpcStrings),
    SetEnabled(bool),
    Shutdown,
}

#[derive(Clone)]
pub struct DiscordRpc {
    tx: Sender<Command>,
}

impl DiscordRpc {
    pub fn spawn(enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel();

        std::thread::Builder::new()
            .name("discord-rpc".to_owned())
            .spawn(move || Worker::new(enabled).run(&rx))
            .expect("failed to spawn the Discord RPC thread");

        Self { tx }
    }

    pub fn set_presence(&self, presence: Presence) {
        self.send(Command::SetPresence(presence));
    }

    pub fn set_strings(&self, strings: RpcStrings) {
        self.send(Command::SetStrings(strings));
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.send(Command::SetEnabled(enabled));
    }

    pub fn shutdown(&self) {
        self.send(Command::Shutdown);
    }

    fn send(&self, command: Command) {
        if self.tx.send(command).is_err() {
            tracing::debug!("Discord RPC worker is gone; dropping command");
        }
    }
}

struct Worker {
    client: DiscordIpcClient,
    enabled: bool,
    connected: bool,
    ever_connected: bool,
    presence: Presence,
    strings: RpcStrings,
    presence_since: i64,
    next_attempt: Instant,
    server_status: String,
}

impl Worker {
    fn new(enabled: bool) -> Self {
        Self {
            client: DiscordIpcClient::new(DISCORD_CLIENT_ID),
            enabled,
            connected: false,
            ever_connected: false,
            presence: Presence::Idle,
            strings: RpcStrings::default(),
            presence_since: chrono::Utc::now().timestamp(),
            next_attempt: Instant::now(),
            server_status: String::new(),
        }
    }

    fn run(mut self, rx: &mpsc::Receiver<Command>) {
        self.publish();

        loop {
            match rx.recv_timeout(self.poll_interval()) {
                Ok(Command::SetPresence(presence)) => self.set_presence(presence),
                Ok(Command::SetStrings(strings)) => self.set_strings(strings),
                Ok(Command::SetEnabled(enabled)) => self.set_enabled(enabled),
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if matches!(self.presence, Presence::Playing { .. }) {
                        let next_status = read_server_status();
                        if next_status != self.server_status {
                            self.server_status = next_status;
                            self.publish();
                        } else if !self.connected {
                            self.publish();
                        }
                    } else {
                        self.publish();
                    }
                }
            }
        }

        self.disconnect();
    }

    fn poll_interval(&self) -> Duration {
        if !self.enabled {
            return IDLE_POLL;
        }
        if self.connected {
            return if matches!(self.presence, Presence::Playing { .. }) {
                PLAYING_POLL
            } else {
                IDLE_POLL
            };
        }

        self.next_attempt
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(100))
    }

    fn set_presence(&mut self, presence: Presence) {
        if self.presence == presence {
            return;
        }

        self.presence = presence;
        self.presence_since = chrono::Utc::now().timestamp();
        self.server_status = if matches!(self.presence, Presence::Playing { .. }) {
            read_server_status()
        } else {
            String::new()
        };
        self.publish();
    }

    fn set_strings(&mut self, strings: RpcStrings) {
        if self.strings == strings {
            return;
        }

        self.strings = strings;
        self.publish();
    }

    fn set_enabled(&mut self, enabled: bool) {
        if self.enabled == enabled {
            return;
        }

        self.enabled = enabled;

        if enabled {
            self.next_attempt = Instant::now();
            self.publish();
        } else {
            self.disconnect();
        }
    }

    fn publish(&mut self) {
        if !self.enabled || !self.ensure_connected() {
            return;
        }

        let (server_details, server_ip) = match self.server_status.split_once('|') {
            Some((d, ip)) => (d.trim(), ip.trim()),
            None => (self.server_status.trim(), ""),
        };

        let (details, state) = match &self.presence {
            Presence::Idle => (
                self.strings.idle_details.as_str(),
                self.strings.idle_state.clone(),
            ),
            Presence::Playing {
                cluster,
                mc_version,
            } => {
                if server_details.is_empty() {
                    (
                        self.strings.playing_details.as_str(),
                        format!("{cluster} ({mc_version})"),
                    )
                } else {
                    (server_details, format!("On Minecraft {mc_version}"))
                }
            }
        };

        let server_icon_url = if is_public_server_ip(server_ip) {
            Some(format!("https://api.mcsrvstat.us/icon/{server_ip}"))
        } else {
            None
        };
        let large_image = server_icon_url.as_deref().unwrap_or(LARGE_IMAGE);
        let large_text = if server_icon_url.is_some() {
            details
        } else {
            "Krylo Client"
        };

        let small_badge_url = server_icon_url
            .as_ref()
            .map(|_| format!("https://kryloclient.krims-code.net/rpc-badge.png?server={server_ip}"));
        let mut assets = Assets::new()
            .large_image(large_image)
            .large_text(large_text);
        if let Some(small_url) = small_badge_url.as_deref() {
            assets = assets
                .small_image(small_url)
                .small_text("Krylo Client");
        }

        let activity = Activity::new()
            .details(details)
            .state(&state)
            .timestamps(Timestamps::new().start(self.presence_since))
            .assets(assets)
            .buttons(vec![Button::new(
                &self.strings.website_button,
                WEBSITE_URL,
            )]);

        if let Err(err) = self.client.set_activity(activity) {
            tracing::warn!("Discord RPC set_activity failed: {err}");
            self.drop_connection();
        }
    }

    fn ensure_connected(&mut self) -> bool {
        if self.connected {
            return true;
        }

        if Instant::now() < self.next_attempt {
            return false;
        }
        self.next_attempt = Instant::now() + RECONNECT_BACKOFF;

        let result = if self.ever_connected {
            self.client.reconnect()
        } else {
            self.client.connect()
        };

        match result {
            Ok(()) => {
                tracing::info!("Discord RPC connected");
                self.connected = true;
                self.ever_connected = true;
                true
            }
            Err(err) => {
                tracing::debug!("Discord RPC connect failed (is Discord running?): {err}");
                false
            }
        }
    }

    fn drop_connection(&mut self) {
        self.connected = false;
        self.next_attempt = Instant::now() + RECONNECT_BACKOFF;
    }

    fn disconnect(&mut self) {
        if !self.connected {
            return;
        }

        let _ = self.client.clear_activity();
        let _ = self.client.close();
        self.connected = false;
    }
}

fn is_public_server_ip(ip: &str) -> bool {
    if ip.is_empty() {
        return false;
    }
    let host = ip.split(':').next().unwrap_or(ip).to_ascii_lowercase();
    !matches!(host.as_str(), "localhost" | "127.0.0.1" | "0.0.0.0")
        && !host.starts_with("192.168.")
        && !host.starts_with("10.")
}

fn read_server_status() -> String {
    let path = std::env::var_os("KRYLO_RPC_STATUS_FILE")
        .map(std::path::PathBuf::from)
        .or_else(|| oneclient_common::paths::data_dir().ok().map(|d| d.join("rpc_status.txt")));
    let Some(path) = path else {
        return String::new();
    };
    std::fs::read_to_string(path)
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}
