mod download;

use zed_extension_api::{
    self as zed, Result,
    serde_json::{self, Value},
    settings::{CommandSettings, LspSettings},
};

const SERVER_NAME: &str = "acdc-lsp";
const INSTALL_HINT: &str =
    "Install acdc-lsp on PATH or set lsp.acdc-lsp.binary.path to the installed executable.";

struct AcdcExtension {
    release: Option<download::Asset>,
}

impl zed::Extension for AcdcExtension {
    fn new() -> Self {
        Self { release: None }
    }

    fn language_server_command(
        &mut self,
        language_server_id: &zed::LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        let settings = LspSettings::for_worktree(SERVER_NAME, worktree)?;
        command_for(
            settings.binary,
            || worktree.which(SERVER_NAME),
            || download::server(language_server_id, &mut self.release),
            || worktree.shell_env(),
        )
    }

    fn language_server_initialization_options(
        &mut self,
        _language_server_id: &zed::LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<Value>> {
        Ok(LspSettings::for_worktree(SERVER_NAME, worktree)?.initialization_options)
    }

    fn language_server_workspace_configuration(
        &mut self,
        _language_server_id: &zed::LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<Value>> {
        Ok(Some(workspace_configuration(
            LspSettings::for_worktree(SERVER_NAME, worktree)?
                .settings
                .as_ref(),
        )))
    }
}

fn command_for(
    binary: Option<CommandSettings>,
    which: impl FnOnce() -> Option<String>,
    download: impl FnOnce() -> Result<String>,
    shell_env: impl FnOnce() -> zed::EnvVars,
) -> Result<zed::Command> {
    let (path, args, overrides) = match binary {
        Some(binary) => (
            binary.path,
            binary.arguments.unwrap_or_default(),
            binary.env,
        ),
        None => (None, Vec::new(), None),
    };

    let command = match path {
        Some(path) if path.trim().is_empty() => {
            return Err(format!("acdc-lsp binary.path is empty. {INSTALL_HINT}"));
        }
        Some(path) => path,
        None => which().map_or_else(download, Ok)?,
    };

    let mut env = shell_env();
    if let Some(overrides) = overrides {
        env.retain(|(key, _)| !overrides.contains_key(key));
        env.extend(overrides);
    }

    Ok(zed::Command { command, args, env })
}

fn workspace_configuration(settings: Option<&Value>) -> Value {
    // Zed looks up the requested workspace/configuration section in this object.
    serde_json::json!({ SERVER_NAME: settings })
}

zed::register_extension!(AcdcExtension);

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn no_download() -> Result<String> {
        panic!("unexpected download")
    }

    fn binary(path: Option<&str>) -> CommandSettings {
        CommandSettings {
            path: path.map(str::to_owned),
            arguments: None,
            env: None,
        }
    }

    #[test]
    fn explicit_path_wins_without_searching_path() {
        let command = command_for(
            Some(binary(Some("/opt/my tools/acdc-lsp"))),
            || panic!("explicit path must not consult PATH"),
            no_download,
            Vec::new,
        )
        .unwrap();
        assert_eq!(command.command, "/opt/my tools/acdc-lsp");
        assert_eq!(command.args, Vec::<String>::new());
    }

    #[test]
    fn path_lookup_is_used_when_no_binary_is_configured() {
        let command = command_for(
            None,
            || Some("/usr/bin/acdc-lsp".to_owned()),
            no_download,
            Vec::new,
        )
        .unwrap();
        assert_eq!(command.command, "/usr/bin/acdc-lsp");
        assert_eq!(command.args, Vec::<String>::new());
    }

    #[test]
    fn options_apply_to_discovered_binary_and_environment() {
        let mut settings = binary(None);
        settings.arguments = Some(vec!["example-argument".to_owned()]);
        settings.env = Some(HashMap::from([
            ("RUST_LOG".to_owned(), "acdc_lsp=debug".to_owned()),
            ("EXTRA".to_owned(), "yes".to_owned()),
        ]));
        let command = command_for(
            Some(settings),
            || Some("/usr/bin/acdc-lsp".to_owned()),
            no_download,
            || {
                vec![
                    ("PATH".to_owned(), "/usr/bin".to_owned()),
                    ("RUST_LOG".to_owned(), "warn".to_owned()),
                ]
            },
        )
        .unwrap();
        assert_eq!(command.command, "/usr/bin/acdc-lsp");
        assert_eq!(command.args, ["example-argument"]);
        assert_eq!(
            command.env.into_iter().collect::<HashMap<_, _>>(),
            HashMap::from([
                ("PATH".to_owned(), "/usr/bin".to_owned()),
                ("RUST_LOG".to_owned(), "acdc_lsp=debug".to_owned()),
                ("EXTRA".to_owned(), "yes".to_owned()),
            ]),
        );
    }

    #[test]
    fn missing_binary_uses_download_with_configured_options() {
        let mut settings = binary(None);
        settings.arguments = Some(vec!["--example".to_owned()]);
        settings.env = Some(HashMap::from([("A".to_owned(), "override".to_owned())]));
        let command = command_for(
            Some(settings),
            || None,
            || Ok("cached/acdc-lsp".to_owned()),
            || vec![("A".to_owned(), "old".to_owned())],
        )
        .unwrap();
        assert_eq!(command.command, "cached/acdc-lsp");
        assert_eq!(command.args, ["--example"]);
        assert_eq!(command.env, [("A".to_owned(), "override".to_owned())]);
    }

    #[test]
    fn download_error_stops_command_creation() {
        let err = command_for(
            None,
            || None,
            || Err("checksum mismatch".into()),
            || panic!("no command to configure"),
        )
        .unwrap_err();
        assert_eq!(err, "checksum mismatch");
    }

    #[test]
    fn empty_configured_path_does_not_fall_back() {
        let err = command_for(
            Some(binary(Some("  "))),
            || panic!("invalid explicit path must not consult PATH"),
            no_download,
            || panic!("no command to configure"),
        )
        .unwrap_err();
        assert!(err.contains("binary.path is empty"));
    }

    #[test]
    fn settings_are_returned_under_the_server_section() {
        let value = serde_json::json!({"backend": "pdf", "compatibilityMode": "draft"});
        assert_eq!(
            workspace_configuration(Some(&value)),
            serde_json::json!({"acdc-lsp": value})
        );
        assert_eq!(
            workspace_configuration(None),
            serde_json::json!({"acdc-lsp": null})
        );
    }
}
