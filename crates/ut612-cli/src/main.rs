use std::io::{ErrorKind, Write};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Args, Parser, Subcommand};
use ut612::{Meter, Reading, hex};

/// Read a UNI-T UT612 LCR meter over USB. Turn on USB mode on the meter first.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Path of the meter, e.g. /dev/hidraw3. Only needed if several devices
    /// have its USB ID.
    #[arg(long, short, env = "UT612_DEVICE")]
    device: Option<String>,
    /// Seconds to wait for a reading.
    #[arg(long, short, default_value = "3", value_parser = seconds)]
    timeout: Duration,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print one fresh reading.
    Read {
        /// As JSON, with values in ohms, henries and farads.
        #[arg(long)]
        json: bool,
    },
    /// Print readings as they come, five a second. The meter repeats a value
    /// until it has a new one.
    Watch {
        /// As JSON, one object per line.
        #[arg(long)]
        json: bool,
        #[command(flatten)]
        count: Count,
    },
    /// Print the frames as they come, undecoded, in hex.
    Raw {
        #[command(flatten)]
        count: Count,
    },
}

#[derive(Args)]
struct Count {
    /// Stop after this many.
    #[arg(long, short = 'n')]
    count: Option<usize>,
}

impl Count {
    fn rounds(&self) -> impl Iterator<Item = usize> {
        0..self.count.unwrap_or(usize::MAX)
    }
}

fn seconds(text: &str) -> Result<Duration, String> {
    let seconds = text.parse().map_err(|_| "not a number".to_string())?;
    Duration::try_from_secs_f64(seconds).map_err(|e| e.to_string())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader went away, as in `ut612 watch | head`.
        Err(e) if is_broken_pipe(&*e) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ut612: {e}");
            ExitCode::FAILURE
        }
    }
}

fn is_broken_pipe(error: &(dyn std::error::Error + 'static)) -> bool {
    let io = error.downcast_ref::<std::io::Error>();
    io.is_some_and(|e| e.kind() == ErrorKind::BrokenPipe)
}

fn run(cli: Cli) -> Result<(), Box<dyn std::error::Error>> {
    let mut meter = match &cli.device {
        Some(path) => Meter::open_path(path)?,
        None => Meter::open()?,
    };
    meter.set_timeout(cli.timeout);
    match cli.command {
        Command::Read { json } => print(&meter.read()?, json)?,
        Command::Watch { json, count } => {
            for _ in count.rounds() {
                match meter.next_reading() {
                    // One odd frame is no reason to stop.
                    Err(e @ ut612::Error::UnknownCode { .. }) => eprintln!("ut612: {e}"),
                    reading => print(&reading?, json)?,
                }
            }
        }
        Command::Raw { count } => {
            for _ in count.rounds() {
                writeln!(std::io::stdout(), "{}", hex(&meter.next_frame()?))?;
            }
        }
    }
    Ok(())
}

fn print(reading: &Reading, json: bool) -> std::io::Result<()> {
    let mut out = std::io::stdout();
    if json {
        writeln!(out, "{}", serde_json::to_string(reading)?)
    } else {
        writeln!(out, "{reading}")
    }
}
