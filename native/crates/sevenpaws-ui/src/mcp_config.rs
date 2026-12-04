use std::path::Path;

use serde_json::json;

pub struct Client {
    pub name: &'static str,
    pub location: &'static str,
}

pub const CLIENTS: [Client; 15] = [
    Client {
        name: "Qoder",
        location: "Settings → MCP",
    },
    Client {
        name: "Claude Code",
        location: ".mcp.json",
    },
    Client {
        name: "Cursor",
        location: ".cursor/mcp.json",
    },
    Client {
        name: "CodeBuddy Code CLI",
        location: "~/.codebuddy/.mcp.json",
    },
    Client {
        name: "ZCode",
        location: "Settings → MCP Servers",
    },
    Client {
        name: "TRAE",
        location: "Settings → MCP",
    },
    Client {
        name: "VS Code",
        location: ".vscode/mcp.json",
    },
    Client {
        name: "Windsurf",
        location: "~/.codeium/windsurf/mcp_config.json",
    },
    Client {
        name: "Codex",
        location: "~/.codex/config.toml",
    },
    Client {
        name: "DeepSeek Harness",
        location: "$DSH_HOME/profiles/web/cordis.patch.yml",
    },
    Client {
        name: "OpenCode",
        location: "~/.config/opencode/opencode.json",
    },
    Client {
        name: "Pi",
        location: "~/.pi/agent/mcp.json",
    },
    Client {
        name: "Cherry Studio",
        location: "Settings → MCP Servers",
    },
    Client {
        name: "WorkBuddy",
        location: "~/.workbuddy/mcp.json",
    },
    Client {
        name: "Antigravity",
        location: "~/.gemini/config/mcp_config.json",
    },
];

pub fn snippet(client: usize, command: &Path, settings_path: &Path) -> String {
    let command = command.to_string_lossy();
    let mut args = vec!["--mcp".to_owned()];
    if settings_path != sevenpaws_config::config_path() {
        args.extend([
            "--settings".into(),
            settings_path.to_string_lossy().into_owned(),
        ]);
    }
    let value = match client {
        6 => json!({"servers":{"7paws":{"type":"stdio","command":command,"args":args}}}),
        8 => {
            return format!(
                "[mcp_servers.7paws]\ncommand = {}\nargs = {}",
                json!(command),
                json!(args)
            );
        }
        9 => {
            return format!(
                "- insert:\n    - id: mcp-7paws\n      name: '@deepseek-ai/dsh-mcp-client'\n      config:\n        serverName: 7paws\n        transport: stdio\n        command: {}\n        args: {}",
                json!(command),
                json!(args)
            );
        }
        10 => {
            let mut full = vec![command.to_string()];
            full.extend(args);
            json!({"mcp":{"7paws":{"type":"local","command":full}}})
        }
        12 => {
            json!({"mcpServers":{"7paws":{"name":"7paws","description":"","baseUrl":"","command":command,"args":args,"isActive":true,"type":"stdio"}}})
        }
        _ => json!({"mcpServers":{"7paws":{"command":command,"args":args}}}),
    };
    serde_json::to_string_pretty(&value).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_formats_quote_executable_and_isolate_preview_data() {
        let command = Path::new(r"E:\My Tools\7paws.exe");
        let path = Path::new(r"E:\My Cats\settings.json");
        for index in 0..CLIENTS.len() {
            let text = snippet(index, command, path);
            assert!(text.contains("--mcp"));
            assert!(text.contains("--settings"));
            if ![8, 9].contains(&index) {
                serde_json::from_str::<serde_json::Value>(&text).unwrap();
            }
        }
        let vscode: serde_json::Value = serde_json::from_str(&snippet(6, command, path)).unwrap();
        assert_eq!(vscode["servers"]["7paws"]["type"], "stdio");
        let standard: serde_json::Value =
            serde_json::from_str(&snippet(0, command, &sevenpaws_config::config_path())).unwrap();
        assert_eq!(standard["mcpServers"]["7paws"]["args"], json!(["--mcp"]));
    }
}
