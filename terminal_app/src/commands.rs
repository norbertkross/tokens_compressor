use tc_compressor::registry::MODELS;

#[derive(Debug, Clone)]
pub struct Command {
    pub name: &'static str,
    pub description: &'static str,
    pub shortcut: &'static str,
}

pub const COMMANDS: &[Command] = &[
    Command {
        name: "/help",
        description: "Show available commands",
        shortcut: "Ctrl+H",
    },
    Command {
        name: "/compress",
        description: "Compress text (or enter text directly)",
        shortcut: "Ctrl+C",
    },
    Command {
        name: "/analyze",
        description: "Analyze token usage of text",
        shortcut: "Ctrl+A",
    },
    Command {
        name: "/history",
        description: "View compression history",
        shortcut: "Ctrl+L",
    },
    Command {
        name: "/stats",
        description: "Show aggregate stats",
        shortcut: "Ctrl+S",
    },
    Command {
        name: "/models",
        description: "List available models",
        shortcut: "Ctrl+M",
    },
    Command {
        name: "/setup",
        description: "Download and install a model",
        shortcut: "Ctrl+D",
    },
    Command {
        name: "/use",
        description: "Switch active compression model",
        shortcut: "Ctrl+U",
    },
    Command {
        name: "/rate",
        description: "Set compression rate (0-1)",
        shortcut: "Ctrl+R",
    },
    Command {
        name: "/export",
        description: "Export last result as JSON",
        shortcut: "Ctrl+E",
    },
    Command {
        name: "/clear",
        description: "Clear terminal",
        shortcut: "Ctrl+X",
    },
    Command {
        name: "/quit",
        description: "Exit TokensCompress",
        shortcut: "Ctrl+Q",
    },
];

pub fn filter_commands(input: &str) -> Vec<&'static Command> {
    if !input.starts_with('/') {
        return Vec::new();
    }
    let term = input.to_lowercase();
    COMMANDS
        .iter()
        .filter(|c| c.name.starts_with(&term) || term == "/")
        .collect()
}

pub fn find_command(name: &str) -> Option<&'static Command> {
    let lower = name.to_lowercase();
    COMMANDS.iter().find(|c| c.name == lower)
}

pub fn model_ids() -> Vec<&'static str> {
    MODELS.iter().map(|m| m.id).collect()
}
