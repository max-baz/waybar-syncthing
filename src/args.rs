use anyhow::Result;
use clap::Parser;
use std::{fs, path::Path};

#[derive(Parser, Debug)]
pub struct Args {
    /// Key or path to file with key
    #[arg(short, long, required = true, env = "SYNCTHING_API_KEY")]
    pub api_key: String,

    /// Base Syncthing API url
    #[arg(
        short,
        long,
        default_value = "http://localhost:8384",
        env = "SYNCTHING_BASE_URL"
    )]
    pub base_url: String,

    /// Show progress from different devices as one entry
    #[arg(long)]
    pub merge_progress: bool,

    /// Hide status when all devices are in sync
    #[arg(long)]
    pub hide_done: bool,
}

impl Args {
    pub fn parse_secret(input: &str) -> Result<String> {
        if Path::new(input).exists() {
            Ok(fs::read_to_string(input)?.trim().to_string())
        } else {
            Ok(input.to_string())
        }
    }
}
