use crate::{api_client::ApiClient, args::Args};
use anyhow::Result;
use serde::Deserialize;
use std::{collections::HashMap, fmt};

const DONE_SYM: &str = "";
const CSS_CLASS: &str = "waybar-syncthing";

#[derive(Debug)]
struct Config {
    hide_done: bool,
    merge_progress: bool,
}

#[derive(Debug)]
pub struct Runner {
    client: ApiClient,
    devices: HashMap<DeviceID, DeviceName>,
    folders: HashMap<FolderID, FolderName>,
    pending: HashMap<DeviceID, HashMap<FolderID, (ProgressPct, NeedBytes)>>,
    since: u64,
    config: Config,
}

impl Runner {
    pub fn new(client: ApiClient, args: &Args) -> Self {
        Self {
            client,
            devices: HashMap::new(),
            folders: HashMap::new(),
            pending: HashMap::new(),
            since: 0,
            config: Config {
                hide_done: args.hide_done,
                merge_progress: args.merge_progress,
            },
        }
    }

    pub fn main_loop(&mut self) -> Result<()> {
        loop {
            self.get_events()?;
            self.print_status();
        }
    }

    fn get_events(&mut self) -> Result<()> {
        let response = self
            .client
            .get(&format!(
                "rest/events?since={}&events=FolderCompletion,DeviceDisconnected",
                self.since
            ))?
            .json::<EventsResponse>()?;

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

        if need_device_refresh || need_folder_refresh {
            self.refresh_devices_and_folders()?;
        }

        response.iter().for_each(|entry| match &entry.data {
            EventsResponseData::FolderCompletion {
                device,
                folder,
                completion,
                ..
            } if *completion == ProgressPct(100.) => {
                self.pending.entry(device.clone()).and_modify(|v| {
                    v.remove(folder);
                });
            }
            EventsResponseData::FolderCompletion {
                device,
                folder,
                completion,
                need_bytes,
            } => {
                self.pending
                    .entry(device.clone())
                    .or_default()
                    .insert(folder.clone(), (*completion, *need_bytes));
            }

            EventsResponseData::DeviceDisconnected { id } => {
                self.pending.remove(id);
            }
        });

        self.since = response.last().map(|entry| entry.id).unwrap_or(self.since);

        self.refresh_connected_devices()?;

        Ok(())
    }

    fn refresh_connected_devices(&mut self) -> Result<()> {
        let response = self
            .client
            .get("rest/system/connections")?
            .json::<SystemConnectionsResponse>()?;

        response
            .connections
            .iter()
            .filter(|(_, v)| !v.connected)
            .for_each(|(id, _)| {
                self.pending.remove(id);
            });

        Ok(())
    }

    fn refresh_devices_and_folders(&mut self) -> Result<()> {
        log::debug!("Refreshing devices...");

        let response = self
            .client
            .get("rest/system/config")?
            .json::<SystemConfigResponse>()?;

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

        Ok(())
    }

    fn print_status(&self) {
        let text = if self.config.merge_progress {
            self.format_pending_text_merged()
        } else {
            self.format_pending_text()
        };

        if text.is_empty() {
            if self.config.hide_done {
                return;
            }

            println!(
                "{}",
                serde_json::json!({
                    "text": format!("{DONE_SYM}"),
                    "class": [CSS_CLASS, "done"]
                })
            );
            return;
        }

        println!(
            "{}",
            serde_json::json!({
                "text": text,
                "tooltip": self.format_pending_tooltip(),
                "class": CSS_CLASS
            })
        );
    }
    fn format_pending_text(&self) -> String {
        self.pending
            .values()
            .flat_map(|folders| {
                folders
                    .iter()
                    .map(|(_, (completion, need_bytes))| format!("{completion}%/{need_bytes}"))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
            .join(" | ")
    }
    fn format_pending_text_merged(&self) -> String {
        // arithmetic mean
        let (completion_count, completion) = self
            .pending
            .values()
            .flat_map(|folders| folders.iter().map(|(_, (completion, _))| *completion))
            .fold((0, ProgressPct(0.0)), |(count, prev), new| {
                (count + 1, ProgressPct(prev.0 + new.0))
            });
        if completion_count == 0 {
            return "".to_string();
        }
        let completion = ProgressPct(completion.0 / completion_count as f64);

        let need_bytes = self
            .pending
            .values()
            .flat_map(|folders| folders.iter().map(|(_, (_, need_bytes))| *need_bytes))
            .fold(NeedBytes(0), |a, b| NeedBytes(a.0 + b.0));

        format!("{completion}%/{need_bytes}")
    }
    fn format_pending_tooltip(&self) -> String {
        self.pending
            .iter()
            .flat_map(|(device, folders)| {
                let device_name = self
                    .devices
                    .get(device)
                    .map(|v| v.as_str())
                    .unwrap_or(device.as_str());
                folders
                    .iter()
                    .map(|(folder, (completion, need_bytes))| {
                        let folder_name = self
                            .folders
                            .get(folder)
                            .map(|v| v.as_str())
                            .unwrap_or(folder.as_str());

                        format!(
                            "{:<10} {:<10} ({:.0}%, {})",
                            format!("{}:", device_name),
                            folder_name,
                            completion,
                            need_bytes
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>()
            .join("\n")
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

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct NeedBytes(u64);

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

#[derive(Deserialize, Debug)]
enum EventsResponseType {
    FolderCompletion,
    DeviceDisconnected,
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
    DeviceDisconnected {
        id: DeviceID,
    },
    FolderCompletion {
        completion: ProgressPct,
        #[serde(rename = "needBytes")]
        need_bytes: NeedBytes,
        device: DeviceID,
        folder: FolderID,
    },
}
