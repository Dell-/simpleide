//! The table of the agents the app knows.

use terminal::lookup::{Program, System};

pub(crate) struct Known {
    pub id: &'static str,
    pub name: &'static str,
    /// The newest name first.
    pub programs: &'static [Program],
    places: Places,
}

/// Where the agent is usually put, as the open row shows it, in the order the search takes the places. The search
/// does not read this: a test holds each place inside what it looks at.
struct Places {
    /// Where its own installer puts it on Linux and macOS.
    own: &'static [&'static str],
    /// Its own installer's place when run as root on Linux; on macOS it is Homebrew's folder.
    linux_root: Option<&'static str>,
    npm: bool,
    homebrew: bool,
    windows: &'static [(&'static str, Whose)],
}

#[derive(Clone, Copy)]
pub(crate) enum Whose {
    OwnInstaller,
    Npm,
    NpmWithNvs,
    NpmWithNvm,
    Homebrew,
    Winget,
}

impl Known {
    /// The places of `system`, each with whose it is.
    pub(crate) fn places(&self, system: System) -> Vec<(String, Whose)> {
        let places = &self.places;
        if system == System::Windows {
            return places.windows.iter().map(|&(place, whose)| (place.to_owned(), whose)).collect();
        }
        // Every agent that npm or Homebrew install has one program name.
        let program = self.programs[0].name;
        let mut shown: Vec<_> = places.own.iter().map(|&place| (place.to_owned(), Whose::OwnInstaller)).collect();
        if places.npm {
            let of_npm = [
                ("~/.npm-global/bin", Whose::Npm),
                ("~/.nvs/default/bin", Whose::NpmWithNvs),
                ("~/.nvm/versions/node/*/bin", Whose::NpmWithNvm),
            ];
            shown.extend(of_npm.map(|(folder, whose)| (format!("{folder}/{program}"), whose)));
        }
        // On Linux Homebrew's folder is searched only when a variable names it.
        if places.homebrew && system == System::Macos {
            let folders = ["/opt/homebrew/bin", "/usr/local/bin"];
            shown.extend(folders.map(|folder| (format!("{folder}/{program}"), Whose::Homebrew)));
        }
        if system == System::Linux {
            shown.extend(places.linux_root.map(|place| (place.to_owned(), Whose::OwnInstaller)));
        }
        shown
    }
}

const fn everywhere(name: &'static str) -> Program {
    Program { name, only_in: &[] }
}

/// In the order they are offered; an id never changes.
pub(crate) const KNOWN: [Known; 9] = [
    Known {
        id: "claude-code",
        name: "Claude Code",
        programs: &[everywhere("claude")],
        places: Places {
            own: &["~/.local/bin/claude", "~/.claude/local/claude"],
            linux_root: None,
            npm: true,
            homebrew: true,
            windows: &[
                (r"%USERPROFILE%\.local\bin\claude.exe", Whose::OwnInstaller),
                (r"%APPDATA%\npm\claude.cmd", Whose::Npm),
                (r"%LOCALAPPDATA%\Microsoft\WinGet\Links\claude.exe", Whose::Winget),
            ],
        },
    },
    Known {
        id: "codex",
        name: "Codex",
        programs: &[everywhere("codex")],
        places: Places {
            own: &["~/.local/bin/codex"],
            linux_root: None,
            npm: true,
            homebrew: true,
            windows: &[
                (r"%APPDATA%\npm\codex.cmd", Whose::Npm),
                (r"%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe", Whose::OwnInstaller),
            ],
        },
    },
    Known {
        id: "gemini-cli",
        name: "Gemini CLI",
        programs: &[everywhere("gemini")],
        places: Places {
            own: &[],
            linux_root: None,
            npm: true,
            homebrew: true,
            windows: &[
                (r"%APPDATA%\npm\gemini.cmd", Whose::Npm),
            ],
        },
    },
    Known {
        id: "github-copilot",
        name: "GitHub Copilot",
        programs: &[everywhere("copilot")],
        places: Places {
            own: &["~/.local/bin/copilot"],
            linux_root: Some("/usr/local/bin/copilot"),
            npm: true,
            homebrew: true,
            windows: &[
                (r"%APPDATA%\npm\copilot.cmd", Whose::Npm),
                (r"%LOCALAPPDATA%\GitHubCopilotCLI\copilot.exe", Whose::Winget),
                (r"%LOCALAPPDATA%\Microsoft\WinGet\Links\copilot.exe", Whose::Winget),
            ],
        },
    },
    Known {
        id: "cursor",
        name: "Cursor",
        programs: &[
            everywhere("grok"),
            // Anybody's program may be named `agent`.
            Program { name: "agent", only_in: &[".grok/bin", "cursor-agent"] },
            everywhere("cursor-agent"),
        ],
        places: Places {
            own: &["~/.local/bin/grok", "~/.grok/bin/grok", "~/.grok/bin/agent", "~/.local/bin/cursor-agent"],
            linux_root: None,
            npm: false,
            homebrew: false,
            windows: &[
                (r"%USERPROFILE%\.grok\bin\grok.exe", Whose::OwnInstaller),
                (r"%LOCALAPPDATA%\cursor-agent\agent.cmd", Whose::OwnInstaller),
                (r"%USERPROFILE%\.grok\bin\agent.exe", Whose::OwnInstaller),
                (r"%LOCALAPPDATA%\cursor-agent\cursor-agent.cmd", Whose::OwnInstaller),
            ],
        },
    },
    Known {
        id: "opencode",
        name: "OpenCode",
        programs: &[everywhere("opencode")],
        places: Places {
            own: &["~/.opencode/bin/opencode"],
            linux_root: None,
            npm: true,
            homebrew: true,
            windows: &[
                (r"%APPDATA%\npm\opencode.cmd", Whose::Npm),
                (r"%USERPROFILE%\.opencode\bin\opencode.exe", Whose::OwnInstaller),
            ],
        },
    },
    Known {
        id: "qwen-code",
        name: "Qwen Code",
        programs: &[everywhere("qwen")],
        places: Places {
            own: &["~/.local/bin/qwen"],
            linux_root: None,
            npm: true,
            homebrew: true,
            windows: &[
                (r"%APPDATA%\npm\qwen.cmd", Whose::Npm),
                (r"%LOCALAPPDATA%\qwen-code\bin\qwen.cmd", Whose::OwnInstaller),
            ],
        },
    },
    Known {
        id: "amp",
        name: "Amp",
        programs: &[everywhere("amp")],
        places: Places {
            own: &["~/.local/bin/amp", "~/bin/amp", "~/.amp/bin/amp"],
            linux_root: None,
            npm: false,
            homebrew: true,
            windows: &[
                (r"%USERPROFILE%\.amp\bin\amp.exe", Whose::OwnInstaller),
            ],
        },
    },
    Known {
        id: "aider",
        name: "Aider",
        programs: &[everywhere("aider")],
        places: Places {
            own: &["~/.local/bin/aider"],
            linux_root: None,
            npm: false,
            homebrew: true,
            windows: &[
                (r"%USERPROFILE%\.local\bin\aider.exe", Whose::OwnInstaller),
            ],
        },
    },
];
