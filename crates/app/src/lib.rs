//! The composition: the components this build includes, handed to the frame.

/// The composition list: the components this build starts, one entry per feature.
pub const COMPONENTS: &[contract::Component] = &[
    #[cfg(feature = "agent-tools")]
    agent_tools_component::COMPONENT,
    #[cfg(feature = "claude-ide")]
    claude_ide_component::COMPONENT,
    #[cfg(feature = "editor")]
    editor_component::COMPONENT,
    #[cfg(feature = "file-tree")]
    file_tree_component::COMPONENT,
    #[cfg(feature = "git")]
    git_component::COMPONENT,
    #[cfg(feature = "terminal")]
    terminal_component::COMPONENT,
    #[cfg(feature = "terminal-host")]
    terminal_host_component::COMPONENT,
    #[cfg(feature = "updates")]
    updates_component::COMPONENT,
];

const _: () = assert!(contract::check_composition(COMPONENTS).is_ok(), "the composition list is faulty");

/// Opens the window; `folder_arg` is the command-line path.
pub fn run(folder_arg: Option<std::ffi::OsString>, restart_file: Option<std::path::PathBuf>) {
    frame::run(COMPONENTS, folder_arg, restart_file);
}

/// `simple-ide mcp`: passes an agent's messages on to the window whose folder holds the working directory.
pub fn mcp() -> Result<(), String> {
    let home = workbench::places::Places::prepare_app_home(&|name| std::env::var_os(name))?;
    let within = std::env::current_dir().map_err(|error| error.to_string())?;
    let name = contract::WINDOW_VARIABLE;
    let window = std::env::var(name).ok().or_else(|| agent_link::variable_of_terminal(name));
    let window = window.and_then(|process| process.parse().ok());
    agent_link::bridge(&home.join(agent_link::FOLDER), &within, window, std::io::stdin(), &mut std::io::stdout(), None)
}
