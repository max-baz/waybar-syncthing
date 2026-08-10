use crate::api_client::ApiClient;
use serde::{de::DeserializeOwned, Deserialize};
use std::{
    collections::{HashMap, HashSet},
    fmt,
    time::Duration,
};

const OFFLINE_POLL_TIME: Duration = Duration::from_secs(2);

#[derive(Debug)]
pub struct Runner {
    client: ApiClient,
    devices: HashMap<DeviceID, DeviceName>,
    connected_devices: HashSet<DeviceID>,
    folders: HashMap<FolderID, FolderName>,
    pending: HashMap<DeviceID, HashMap<FolderID, PendingStatus>>,
    since: u64,
    offline: bool,
}

impl Runner {
    pub fn new(client: ApiClient) -> Self {
        Self {
            client,
            devices: HashMap::new(),
            connected_devices: HashSet::new(),
            folders: HashMap::new(),
            pending: HashMap::new(),
            since: 0,
            offline: false,
        }
    }

    pub fn main_loop(&mut self) -> ! {
        if self.refresh_connected_devices() && self.refresh_devices_and_folders() {
            self.print_status();
        }

        loop {
            if self.offline {
                std::thread::sleep(OFFLINE_POLL_TIME);
                self.wait_online();
                continue;
            }
            self.get_events();
            if !self.offline {
                self.print_status();
            }
        }
    }

    fn get<T: DeserializeOwned>(&mut self, url: &str) -> Option<T> {
        match self.client.get(url).and_then(|response| response.json()) {
            Ok(response) => Some(response),
            Err(error) => {
                self.offline_on_error(error);
                None
            }
        }
    }

    fn wait_online(&mut self) {
        if self.refresh_connected_devices() && self.refresh_devices_and_folders() {
            self.offline = false;
            self.print_status();
        }
    }

    fn get_events(&mut self) {
        let Some(response) = self.get::<EventsResponse>(&format!(
            "rest/events?since={}&events=FolderCompletion,DeviceConnected,DeviceDisconnected",
            self.since
        )) else {
            return;
        };

        let need_device_refresh = response
            .iter()
            .filter_map(|entry| match &entry.data {
                EventsResponseData::FolderCompletion { device, .. } => Some(device),
                _ => None,
            })
            .any(|item| !self.devices.contains_key(item));

        let need_folder_refresh = response
            .iter()
            .filter_map(|entry| match &entry.data {
                EventsResponseData::FolderCompletion { folder, .. } => Some(folder),
                _ => None,
            })
            .any(|item| !self.folders.contains_key(item));

        if (need_device_refresh || need_folder_refresh) && !self.refresh_devices_and_folders() {
            return;
        }

        response.iter().for_each(|entry| match &entry.data {
            EventsResponseData::FolderCompletion {
                device,
                folder,
                completion,
                need_bytes,
                global_bytes,
            } => {
                self.pending.entry(device.clone()).or_default().insert(
                    folder.clone(),
                    PendingStatus {
                        completion: *completion,
                        need_bytes: *need_bytes,
                        global_bytes: *global_bytes,
                    },
                );
            }
            EventsResponseData::DeviceConnected {} => {}
            EventsResponseData::DeviceDisconnected { id } => {
                self.pending.remove(id);
            }
        });

        self.since = response.last().map(|entry| entry.id).unwrap_or(self.since);

        if !self.refresh_connected_devices() {
            return;
        }
        if self
            .connected_devices
            .iter()
            .any(|id| !self.devices.contains_key(id))
            && !self.refresh_devices_and_folders()
        {
            return;
        }
        self.clear_if_complete();
    }

    fn clear_if_complete(&mut self) {
        if self
            .pending
            .values()
            .flat_map(HashMap::values)
            .all(|status| status.completion == ProgressPct(100.0))
        {
            self.pending.clear();
        }
    }

    fn refresh_connected_devices(&mut self) -> bool {
        let Some(response) = self.get::<SystemConnectionsResponse>("rest/system/connections")
        else {
            return false;
        };

        response
            .connections
            .iter()
            .filter(|(_, v)| !v.connected)
            .for_each(|(id, _)| {
                self.pending.remove(id);
            });

        self.connected_devices = response
            .connections
            .into_iter()
            .filter(|(_, v)| v.connected)
            .map(|(id, _)| id)
            .collect();

        true
    }

    fn refresh_devices_and_folders(&mut self) -> bool {
        log::debug!("Refreshing devices...");

        let Some(response) = self.get::<SystemConfigResponse>("rest/system/config") else {
            return false;
        };

        self.devices = response
            .devices
            .into_iter()
            .map(|entry| (entry.device_id, entry.name))
            .collect();

        self.folders = response
            .folders
            .into_iter()
            .map(|entry| (entry.id, entry.label))
            .collect();

        true
    }

    fn offline_on_error(&mut self, e: reqwest::Error) {
        if self.offline {
            return;
        }

        eprintln!("Syncthing API request failed; setting offline status: {e}");
        println!(
            "{}",
            serde_json::json!({
                "tooltip": "Syncthing is offline",
                "alt": "offline",
                "class": "offline",
            })
        );
        self.offline = true;
        self.since = 0;
        self.devices.clear();
        self.connected_devices.clear();
        self.folders.clear();
        self.pending.clear();
    }

    fn print_status(&self) {
        let Some(tooltip) = self.format_devices_info_tooltip() else {
            println!(
                "{}",
                serde_json::json!({
                    "tooltip": "No connected devices",
                    // icon name from format-icons
                    "alt": "disconnected",
                    "class": "disconnected",
                })
            );
            return;
        };

        let Some(text) = self.format_summary() else {
            println!(
                "{}",
                serde_json::json!({
                    "tooltip": tooltip,
                    "alt": "done",
                    "class": "done",
                })
            );
            return;
        };

        println!(
            "{}",
            serde_json::json!({
                "text": text,
                "tooltip": tooltip,
                "alt": "progress",
                "class": "progress",
            })
        );
    }
    fn format_summary(&self) -> Option<String> {
        let mut completion_sum = 0.0;
        let mut weighted_completion_sum = 0.0;
        let mut total_bytes = 0_u128;
        let mut need_bytes = 0_u64;
        let mut count = 0_u64;

        for status in self.pending.values().flat_map(HashMap::values) {
            completion_sum += status.completion.0;
            weighted_completion_sum += status.completion.0 * status.global_bytes.0 as f64;
            total_bytes += status.global_bytes.0 as u128;
            need_bytes = need_bytes.saturating_add(status.need_bytes.0);
            count += 1;
        }

        if count == 0 {
            return None;
        }

        let completion = if total_bytes == 0 {
            ProgressPct(completion_sum / count as f64)
        } else {
            ProgressPct(weighted_completion_sum / total_bytes as f64)
        };

        Some(format!("{completion}%/{}", NeedBytes(need_bytes)))
    }
    fn format_devices_info_tooltip(&self) -> Option<String> {
        let mut details = self
            .pending
            .iter()
            .flat_map(|(device, folders)| {
                let device_name = self
                    .devices
                    .get(device)
                    .map(|name| name.as_str())
                    .unwrap_or(device.as_str());
                let device_label = format!("{device_name}:");
                folders.iter().filter_map(move |(folder, status)| {
                    // hide line when 100% completion
                    if status.completion.0 == 100.0 {
                        return None;
                    }

                    let folder_name = self
                        .folders
                        .get(folder)
                        .map(|name| name.as_str())
                        .unwrap_or(folder.as_str());

                    Some(format!(
                        "{device_label:<10} {folder_name:<10} ({:.0}%, {})",
                        status.completion, status.need_bytes,
                    ))
                })
            })
            .collect::<Vec<_>>();
        details.sort_unstable();

        if self.connected_devices.is_empty() {
            return None;
        }

        let mut devices = self
            .connected_devices
            .iter()
            .map(|id| {
                let name = self
                    .devices
                    .get(id)
                    .map(|name| name.as_str())
                    .unwrap_or(id.as_str());
                let syncing = self.pending.get(id).is_some_and(|folders| {
                    folders.values().any(|status| status.completion.0 != 100.0)
                });
                let status = if syncing { "in progress" } else { "synced" };
                let device_label = format!("{name}:");
                format!("{device_label:<10} {status}")
            })
            .collect::<Vec<_>>();
        devices.sort_unstable();

        let device_status = devices.join("\n");
        if details.is_empty() {
            return Some(device_status);
        }

        Some(format!("{}\n\n{device_status}", details.join("\n")))
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
struct DeviceID(String);

impl DeviceID {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
struct DeviceName(String);

impl DeviceName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
struct ProgressPct(f64);

impl fmt::Display for ProgressPct {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0.floor())
    }
}

#[derive(Debug)]
struct PendingStatus {
    completion: ProgressPct,
    need_bytes: NeedBytes,
    global_bytes: GlobalBytes,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct NeedBytes(u64);

#[derive(Deserialize, Debug, Clone, Copy)]
struct GlobalBytes(u64);

impl fmt::Display for NeedBytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const BYTES_IN_KIB: u64 = 1024;
        const BYTES_IN_MIB: u64 = 1024 * 1024;
        const BYTES_IN_GIB: u64 = 1024 * 1024 * 1024;

        let mut format_number = |mult: u64, suffix: &str| {
            let value = self.0 as f64 / mult as f64;
            let s = if value.fract() == 0.0 {
                format!("{:.0}", value)
            } else {
                format!("{:.2}", value)
            };
            write!(f, "{s} {suffix}")
        };

        match self.0 {
            ..BYTES_IN_KIB => format_number(1, "B"),
            BYTES_IN_KIB..BYTES_IN_MIB => format_number(BYTES_IN_KIB, "KiB"),
            BYTES_IN_MIB..BYTES_IN_GIB => format_number(BYTES_IN_MIB, "MiB"),
            BYTES_IN_GIB.. => format_number(BYTES_IN_GIB, "GiB"),
        }
    }
}

#[derive(Deserialize, Debug)]
struct SystemConnectionsResponse {
    connections: HashMap<DeviceID, SystemConnectionsResponseDevice>,
}

#[derive(Deserialize, Debug)]
struct SystemConnectionsResponseDevice {
    connected: bool,
}

#[derive(Deserialize, Debug)]
struct SystemConfigResponse {
    devices: Vec<SystemConfigResponseDevice>,
    folders: Vec<SystemConfigResponseFolder>,
}

#[derive(Deserialize, Debug)]
struct SystemConfigResponseDevice {
    #[serde(rename = "deviceID")]
    device_id: DeviceID,
    name: DeviceName,
}

#[derive(Deserialize, Debug)]
struct SystemConfigResponseFolder {
    id: FolderID,
    label: FolderName,
}

type EventsResponse = Vec<EventsResponseEntry>;

#[derive(Deserialize, Debug)]
struct EventsResponseEntry {
    id: u64,
    #[serde(flatten)]
    data: EventsResponseData,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
struct FolderID(String);

impl FolderID {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
struct FolderName(String);

impl FolderName {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Deserialize, Debug)]
#[serde(tag = "type", content = "data")]
enum EventsResponseData {
    DeviceConnected {},
    DeviceDisconnected {
        id: DeviceID,
    },
    FolderCompletion {
        completion: ProgressPct,
        #[serde(rename = "needBytes")]
        need_bytes: NeedBytes,
        #[serde(rename = "globalBytes")]
        global_bytes: GlobalBytes,
        device: DeviceID,
        folder: FolderID,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::args::Args;

    fn runner_with_base_url(base_url: &str) -> Runner {
        let args = Args {
            api_key: "test".to_string(),
            base_url: base_url.to_string(),
        };
        Runner::new(ApiClient::new(&args).unwrap())
    }

    fn runner() -> Runner {
        runner_with_base_url("http://localhost")
    }

    fn insert_status(
        runner: &mut Runner,
        device: &str,
        folder: &str,
        completion: f64,
        need_bytes: u64,
        global_bytes: u64,
    ) {
        runner
            .pending
            .entry(DeviceID(device.to_string()))
            .or_default()
            .insert(
                FolderID(folder.to_string()),
                PendingStatus {
                    completion: ProgressPct(completion),
                    need_bytes: NeedBytes(need_bytes),
                    global_bytes: GlobalBytes(global_bytes),
                },
            );
    }

    #[test]
    fn summary_calculates_percentage_from_total_bytes() {
        let mut runner = runner();
        insert_status(&mut runner, "device", "small", 100.0, 0, 100);
        insert_status(&mut runner, "device", "large", 0.0, 900, 900);

        assert_eq!(runner.format_summary().as_deref(), Some("10%/900 B"));
    }

    #[test]
    fn completed_folders_remain_in_summary_to_prevent_progress_regression() {
        let mut runner = runner();
        insert_status(&mut runner, "device", "complete", 100.0, 0, 900);
        insert_status(&mut runner, "device", "pending", 50.0, 50, 100);

        runner.clear_if_complete();
        assert_eq!(runner.format_summary().as_deref(), Some("95%/50 B"));

        insert_status(&mut runner, "device", "pending", 60.0, 40, 100);
        runner.clear_if_complete();
        assert_eq!(runner.format_summary().as_deref(), Some("96%/40 B"));

        insert_status(&mut runner, "device", "pending", 100.0, 0, 100);
        runner.clear_if_complete();
        assert!(runner.pending.is_empty());
    }

    #[test]
    fn zero_byte_summary_uses_reported_completion() {
        let mut runner = runner();
        insert_status(&mut runner, "device", "empty", 75.0, 0, 0);

        assert_eq!(runner.format_summary().as_deref(), Some("75%/0 B"));
    }

    #[test]
    fn tooltip_shows_pending_details_and_status_for_every_connected_device() {
        let mut runner = runner();
        runner.devices.insert(
            DeviceID("laptop-id".to_string()),
            DeviceName("laptop".to_string()),
        );
        runner.devices.insert(
            DeviceID("desktop-id".to_string()),
            DeviceName("desktop".to_string()),
        );
        runner.folders.insert(
            FolderID("photos-id".to_string()),
            FolderName("photos".to_string()),
        );
        runner
            .connected_devices
            .insert(DeviceID("laptop-id".to_string()));
        runner
            .connected_devices
            .insert(DeviceID("desktop-id".to_string()));
        insert_status(&mut runner, "laptop-id", "photos-id", 42.0, 1024, 2048);
        insert_status(&mut runner, "desktop-id", "archive-id", 100.0, 0, 2048);

        assert_eq!(
            runner.format_devices_info_tooltip().as_deref(),
            Some("laptop:    photos     (42%, 1 KiB)\n\ndesktop:   synced\nlaptop:    in progress")
        );
    }

    #[test]
    fn tooltip_uses_device_id_when_name_is_not_loaded() {
        let mut runner = runner();
        runner
            .connected_devices
            .insert(DeviceID("device-id".to_string()));

        assert_eq!(
            runner.format_devices_info_tooltip().as_deref(),
            Some("device-id: synced")
        );
    }

    #[test]
    fn tooltip_is_absent_when_no_devices_are_connected() {
        assert_eq!(runner().format_devices_info_tooltip(), None);
    }

    #[test]
    fn api_error_sets_offline_and_discards_stale_status() {
        let mut runner = runner_with_base_url("not a URL");
        runner
            .connected_devices
            .insert(DeviceID("device-id".to_string()));
        insert_status(&mut runner, "device-id", "folder-id", 42.0, 100, 200);
        runner.since = 10;

        assert!(!runner.refresh_connected_devices());
        assert!(runner.offline);
        assert_eq!(runner.since, 0);
        assert!(runner.connected_devices.is_empty());
        assert!(runner.pending.is_empty());
    }

    #[test]
    fn device_connected_event_accepts_ignored_payload() {
        let event = serde_json::from_value::<EventsResponseEntry>(serde_json::json!({
            "id": 1,
            "type": "DeviceConnected",
            "data": {
                "id": "device-id",
                "addr": "127.0.0.1:22000"
            }
        }))
        .unwrap();

        assert!(matches!(event.data, EventsResponseData::DeviceConnected {}));
    }
}
