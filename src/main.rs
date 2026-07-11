//! Subspace Explorer - A TUI client for the Subspace blockchain

// Import modules from the library crate
use subspace_explorer::{
    event::{Event, EventHandler},
    ui::{BlockView, StatusBar},
    State, DEFAULT_NODE_URL,
};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use crossterm::event::KeyCode;
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    widgets::{Block, Borders, Paragraph},
    Terminal,
};
use std::time::Duration;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[arg(long, env = "SUBSPACE_EXPLORER_ENDPOINT", default_value = DEFAULT_NODE_URL)]
    endpoint: String,
    #[arg(long, default_value_t = 10)]
    timeout: u64,
    #[arg(long)]
    allow_insecure_remote: bool,
    #[arg(long, value_enum, default_value_t = Output::Table)]
    output: Output,
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Output {
    Table,
    Json,
}

#[derive(Subcommand)]
enum Command {
    /// Print node and finalized-chain information.
    Info,
    /// List runtime pallets from SCALE metadata.
    Pallets,
    /// List JSON-RPC methods advertised by the node.
    Methods,
    /// Make an RPC call. Mutating/unknown methods require --allow-unsafe.
    Rpc {
        method: String,
        #[arg(long, default_value = "[]")]
        params: String,
        #[arg(long)]
        allow_unsafe: bool,
    },
    /// Launch the interactive terminal UI.
    Tui,
}

/// Main entry point for the application
#[tokio::main]
async fn main() -> Result<()> {
    // Initialize logging
    pretty_env_logger::init();
    log::info!("Starting Subspace Explorer TUI");

    let cli = Cli::parse();
    if !matches!(cli.command, None | Some(Command::Tui)) {
        return run_command(cli).await;
    }

    // Create application state
    let mut state = State::new();

    // Initialize the terminal
    let mut stdout = std::io::stdout();
    crossterm::execute!(
        &mut stdout,
        crossterm::terminal::EnterAlternateScreen,
        crossterm::event::EnableMouseCapture,
    )?;

    // Enable raw mode for proper key handling
    crossterm::terminal::enable_raw_mode()?;

    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;
    terminal.clear()?;
    terminal.hide_cursor()?;

    // Initialize blockchain client
    match state.init_client(&cli.endpoint).await {
        Ok(_) => {
            state.app.set_connected(true);
            if let Some(client) = &state.client {
                // Get chain name
                match client.chain_name().await {
                    Ok(chain_name) => {
                        state.app.set_chain_name(chain_name);
                        log::info!("Connected to chain: {}", state.app.chain_name());

                        // Get latest block number
                        match client.latest_block_number().await {
                            Ok(block_number) => {
                                state.app.latest_block = Some(block_number);
                                log::info!("Latest block: #{}", block_number);
                            }
                            Err(e) => {
                                log::error!("Failed to fetch latest block: {}", e);
                            }
                        }
                    }
                    Err(e) => {
                        log::error!("Failed to fetch chain name: {}", e);
                        state.app.set_connected(false);
                    }
                }
            }
        }
        Err(e) => {
            log::error!("Failed to initialize client: {}", e);
            state.app.set_connected(false);
        }
    }

    // Create an event handler
    let mut event_handler = EventHandler::new(250);
    let mut should_quit = false;

    // Main application loop
    while !should_quit {
        // Render the UI
        terminal.draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3), // Header
                    Constraint::Min(1),    // Main content
                    Constraint::Length(3), // Status bar
                ])
                .split(f.size());

            // Draw header
            let header =
                Paragraph::new("Subspace Explorer").block(Block::default().borders(Borders::ALL));
            f.render_widget(header, chunks[0]);

            // Draw main content - split into left and right panels
            let content_chunks = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(40), // Left panel (block list in the future)
                    Constraint::Percentage(60), // Right panel (block details)
                ])
                .split(chunks[1]);

            // Draw block list placeholder (left panel)
            let block_list = Paragraph::new("Block list will go here")
                .block(Block::default().borders(Borders::ALL).title("Blocks"));
            f.render_widget(block_list, content_chunks[0]);

            // Draw block details (right panel)
            if let Some(block_view) = &state.app.current_block {
                block_view.draw(f, content_chunks[1]);
            } else {
                // Initialize with a default block view if none exists
                let default_block = BlockView::new(state.app.latest_block.unwrap_or(0));
                default_block.draw(f, content_chunks[1]);
                state.app.current_block = Some(default_block);
            }

            // Draw the status bar
            let status_bar = StatusBar::new(
                format!(
                    "Connected to {} | Block: {}",
                    state.app.chain_name(),
                    state.app.latest_block_number()
                ),
                state.app.connected,
            );
            f.render_widget(status_bar, chunks[2]);
        })?;

        // Handle events with a timeout
        if let Ok(Some(Event::Key(key))) =
            tokio::time::timeout(Duration::from_millis(100), event_handler.next()).await
        {
            match key.code {
                KeyCode::Char('q') => {
                    log::info!("Quit requested");
                    should_quit = true;
                }
                KeyCode::Char('r') => {
                    log::info!("Refreshing data...");
                    if let Some(client) = &state.client {
                        match client.latest_block_number().await {
                            Ok(block_number) => {
                                state.app.latest_block = Some(block_number);
                                log::info!("Refreshed latest block: #{}", block_number);

                                // Never invent chain data: show only the finalized
                                // height until full block decoding is available.
                                state.app.current_block = Some(BlockView::new(block_number));
                            }
                            Err(e) => {
                                log::error!("Failed to fetch latest block: {}", e);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // Clean up the terminal
    terminal.clear()?;
    terminal.show_cursor()?;
    crossterm::execute!(
        terminal.backend_mut(),
        crossterm::terminal::LeaveAlternateScreen,
        crossterm::event::DisableMouseCapture,
    )?;
    crossterm::terminal::disable_raw_mode()?;

    Ok(())
}

async fn run_command(cli: Cli) -> Result<()> {
    let client = subspace_explorer::client::SubspaceClient::connect(
        &cli.endpoint,
        Duration::from_secs(cli.timeout),
        cli.allow_insecure_remote,
    )
    .await?;
    let value = match cli.command.expect("command checked above") {
        Command::Info => serde_json::to_value(client.chain_info().await?)?,
        Command::Pallets => serde_json::to_value(client.pallets())?,
        Command::Methods => serde_json::to_value(client.rpc_methods().await?)?,
        Command::Rpc {
            method,
            params,
            allow_unsafe,
        } => {
            let params: Vec<serde_json::Value> =
                serde_json::from_str(&params).context("--params must be a JSON array")?;
            client.raw_request(&method, &params, allow_unsafe).await?
        }
        Command::Tui => unreachable!(),
    };
    match cli.output {
        Output::Json => println!("{}", serde_json::to_string_pretty(&value)?),
        Output::Table => print_human(&value),
    }
    Ok(())
}

fn print_human(value: &serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, value) in map {
                println!("{key:24} {}", scalar(value));
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                println!("{}", scalar(value));
            }
        }
        value => println!("{}", scalar(value)),
    }
}

fn scalar(value: &serde_json::Value) -> String {
    value
        .as_str()
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;

    #[test]
    #[serial]
    fn test_main_app_initialization() -> Result<()> {
        // This is a simple test to verify the app can be created
        let app = subspace_explorer::App::new();
        assert!(!app.should_quit);
        Ok(())
    }
}
