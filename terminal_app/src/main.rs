mod app;
mod banner;
mod commands;
mod diff;
mod input_field;
mod theme;
mod tui;
mod ui;

fn main() -> anyhow::Result<()> {
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if tc_cli::is_cli_invocation(&args) {
        tc_cli::run()
    } else {
        tui::run()
    }
}
