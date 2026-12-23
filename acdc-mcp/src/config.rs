use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};

use acdc_parser::{AttributeValue, CompatibilityMode, OptionsBuilder};
use clap::Parser;
use serde::Serialize;

use crate::error::{Error, Result};

const MAX_FILE_BYTES: usize = 1024 * 1024;

#[derive(Debug, Parser)]
#[command(version, about)]
pub(super) struct Cli {
    /// Search and include roots, added to the current project directory by default. Repeat as needed.
    #[arg(long)]
    root: Vec<PathBuf>,
    /// Use only --root directories; do not add the current project directory.
    #[arg(long, requires = "root")]
    strictly_root_folders: bool,
    /// Parser compatibility mode, independent of document attributes and allowed roots.
    #[arg(long, value_name = "MODE", default_value_t = CompatibilityMode::default())]
    compatibility_mode: CompatibilityMode,
    /// Document attribute: NAME=VALUE, NAME (set), or NAME! (unset). Repeat as needed.
    ///
    /// The assignment takes precedence over documents. To let documents change it, add `@` to the name or value: `NAME=VALUE@`, `NAME@=VALUE`, or `!NAME=@`.
    #[arg(short = 'a', long = "attribute", value_parser = parse_attribute)]
    attributes: Vec<AttributeFlag>,
}

impl Cli {
    pub(super) fn into_config(mut self) -> Result<Config> {
        if !self.strictly_root_folders {
            let current_directory = match std::env::var_os("CLAUDE_PROJECT_DIR") {
                Some(directory) => PathBuf::from(directory),
                None => std::env::current_dir()?,
            };
            self.root.push(current_directory);
        }
        Config::new(
            self.root,
            startup_attributes(self.attributes),
            self.compatibility_mode,
        )
    }
}

/// A startup attribute. The document can change it unless it is locked.
#[derive(Clone, Debug, Serialize)]
pub(super) struct StartupAttribute {
    value: AttributeValue<'static>,
    locked: bool,
}

fn attribute_key(name: &str) -> String {
    // Match the parser's character-by-character lowercase conversion.
    name.chars().flat_map(char::to_lowercase).collect()
}

#[derive(Clone, Debug)]
struct AttributeFlag {
    /// The text before `=`, including modifiers.
    key: String,
    name: String,
    attribute: StartupAttribute,
}

fn strip_soft_modifier(text: &str) -> (&str, bool) {
    text.strip_suffix('@')
        .map_or((text, false), |text| (text, true))
}

fn parse_attribute(input: &str) -> std::result::Result<AttributeFlag, String> {
    let (key, value) = input
        .split_once('=')
        .map_or((input, None), |(key, value)| (key, Some(value)));
    let (name, soft_name) = strip_soft_modifier(key);
    let (name, value, soft) =
        if let Some(name) = name.strip_prefix('!').or_else(|| name.strip_suffix('!')) {
            let soft = soft_name || value == Some("@");
            (name, AttributeValue::Bool(false), soft)
        } else {
            match value {
                None => (name, AttributeValue::Bool(true), soft_name),
                // A name modifier protects a literal trailing @ in the value.
                Some(text) if soft_name => (name, text.to_owned().into(), true),
                Some(text) => {
                    let (text, soft) = strip_soft_modifier(text);
                    (name, text.to_owned().into(), soft)
                }
            }
        };
    if name.is_empty() || name.chars().any(char::is_whitespace) {
        return Err("attribute names must be non-empty and contain no whitespace".into());
    }
    Ok(AttributeFlag {
        key: key.to_owned(),
        name: attribute_key(name),
        attribute: StartupAttribute {
            value,
            locked: !soft,
        },
    })
}

/// Resolve repeated flags as `acdc convert` does: a repeated key changes its
/// value in place, then the last key for each name wins.
fn startup_attributes(flags: Vec<AttributeFlag>) -> BTreeMap<String, StartupAttribute> {
    let mut unique: Vec<AttributeFlag> = Vec::with_capacity(flags.len());
    for flag in flags {
        if let Some(earlier) = unique.iter_mut().find(|earlier| earlier.key == flag.key) {
            *earlier = flag;
        } else {
            unique.push(flag);
        }
    }
    unique
        .into_iter()
        .map(|flag| (flag.name, flag.attribute))
        .collect()
}

#[derive(Clone, Debug)]
pub(super) struct Config {
    roots: Vec<PathBuf>,
    compatibility_mode: CompatibilityMode,
    attributes: BTreeMap<String, StartupAttribute>,
}

impl Config {
    fn new(
        roots: Vec<PathBuf>,
        attributes: BTreeMap<String, StartupAttribute>,
        compatibility_mode: CompatibilityMode,
    ) -> Result<Self> {
        let mut canonical = BTreeSet::new();
        for root in roots {
            let root = root.canonicalize()?;
            if !root.is_dir() {
                return Err(Error::Input(format!("not a directory: {}", root.display())));
            }
            canonical.insert(root);
        }
        if canonical.is_empty() {
            return Err(Error::Input("at least one --root is required".into()));
        }
        Ok(Self {
            roots: canonical.into_iter().collect(),
            compatibility_mode,
            attributes,
        })
    }

    pub(super) fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub(super) fn compatibility_mode(&self) -> CompatibilityMode {
        self.compatibility_mode
    }

    pub(super) fn attributes(&self) -> &BTreeMap<String, StartupAttribute> {
        &self.attributes
    }

    pub(super) fn apply_attributes(
        &self,
        mut options: OptionsBuilder,
        request: &BTreeMap<String, AttributeValue<'static>>,
    ) -> OptionsBuilder {
        let mut attributes = self.attributes.clone();
        for (name, value) in request {
            attributes.insert(
                attribute_key(name),
                StartupAttribute {
                    value: value.clone(),
                    locked: true,
                },
            );
        }

        // A backend default makes the parser take these protected values
        // from the backend too. Supply them together after resolving requests.
        let backend_default = attributes.get("backend").is_some_and(|attr| !attr.locked);
        for (name, attr) in attributes {
            let backend_value = backend_default
                && matches!(
                    name.as_str(),
                    "basebackend" | "filetype" | "htmlsyntax" | "embedded"
                );
            options = if attr.locked && !backend_value {
                options.with_attribute(name, attr.value)
            } else {
                options.with_default_attribute(name, attr.value)
            };
        }
        options
    }

    pub(super) fn check_path(&self, path: &Path) -> Result<PathBuf> {
        let canonical = path.canonicalize()?;
        if self.roots.iter().any(|root| canonical.starts_with(root)) {
            Ok(canonical)
        } else {
            Err(Error::Input(format!(
                "path is outside the configured roots: {}",
                path.display()
            )))
        }
    }

    pub(super) fn resolve(&self, input: &Path) -> Result<PathBuf> {
        if input.is_absolute() {
            return self.check_path(input);
        }
        let mut matches = BTreeSet::new();
        for root in &self.roots {
            let candidate = root.join(input);
            if candidate.try_exists()? {
                matches.insert(self.check_path(&candidate)?);
            }
        }
        match matches.len() {
            0 => Err(Error::Input(format!("path not found: {}", input.display()))),
            1 => Ok(matches.into_iter().next().expect("one path")),
            _ => Err(Error::Input(format!(
                "relative path matches multiple roots; use an absolute path: {}",
                input.display()
            ))),
        }
    }

    pub(super) fn read(&self, path: &Path) -> Result<(PathBuf, Vec<u8>)> {
        let path = self.check_path(path)?;
        if !path.metadata()?.is_file() {
            return Err(Error::Input(format!(
                "not a regular file: {}",
                path.display()
            )));
        }
        let file = File::open(&path)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Err(Error::Input(format!(
                "not a regular file: {}",
                path.display()
            )));
        }
        if metadata.len() > MAX_FILE_BYTES as u64 {
            return Err(Error::Input(format!(
                "file exceeds 1 MiB: {}",
                path.display()
            )));
        }
        let mut bytes = Vec::new();
        file.take((MAX_FILE_BYTES + 1) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_FILE_BYTES {
            return Err(Error::Input(format!(
                "file exceeds 1 MiB: {}",
                path.display()
            )));
        }
        if bytes.contains(&0) {
            return Err(Error::Input(format!("binary file: {}", path.display())));
        }
        Ok((path, bytes))
    }
}

pub(super) fn is_asciidoc(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["adoc", "asciidoc", "asc"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

#[cfg(test)]
mod tests {
    use acdc_parser::AttributeValue;
    use clap::Parser;

    use super::Cli;

    #[test]
    fn strictly_root_folders_requires_an_explicit_root() {
        let error = Cli::try_parse_from(["acdc-mcp", "--strictly-root-folders"]).unwrap_err();
        assert_eq!(
            error.kind(),
            clap::error::ErrorKind::MissingRequiredArgument
        );
        assert!(error.to_string().contains("--root"));
    }

    #[test]
    fn startup_attributes_preserve_exclamation_marks_in_values() {
        let cli = Cli::try_parse_from([
            "reader",
            "--root",
            ".",
            "-a",
            "product=Widget!",
            "-a",
            "enabled",
            "-a",
            "disabled!",
        ])
        .unwrap();
        for (flag, (name, value)) in cli.attributes.iter().zip([
            ("product", AttributeValue::from("Widget!")),
            ("enabled", AttributeValue::Bool(true)),
            ("disabled", AttributeValue::Bool(false)),
        ]) {
            assert_eq!(flag.name, name);
            assert_eq!(flag.attribute.value, value);
            assert!(flag.attribute.locked);
        }
        for invalid in ["=value", "@", "!", "!@", "@=value", "two words=value"] {
            assert!(
                Cli::try_parse_from(["reader", "--root", ".", "-a", invalid]).is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn startup_attribute_modifiers_select_value_and_lock() {
        let set = |text: &'static str| AttributeValue::from(text);
        let unset = AttributeValue::Bool(false);
        for (flags, value, locked) in [
            (&["x=a"][..], set("a"), true),
            (&["x=a@"], set("a"), false),
            (&["x@=a"], set("a"), false),
            (&["x@=a@"], set("a@"), false),
            (&["x@"], AttributeValue::Bool(true), false),
            (&["!x"], unset.clone(), true),
            (&["!x=@"], unset.clone(), false),
            (&["x!=@"], unset.clone(), false),
            (&["x!@"], unset, false),
            (&["x=a", "x=b@"], set("b"), false),
            (&["x=a@", "X=b"], set("b"), true),
            (&["x=a", "x@=b", "x=c"], set("b"), false),
        ] {
            let mut arguments = vec!["acdc-mcp"];
            for flag in flags {
                arguments.extend(["-a", flag]);
            }
            let cli = Cli::try_parse_from(arguments).unwrap();
            let attributes = super::startup_attributes(cli.attributes);
            assert_eq!(attributes.len(), 1, "{flags:?}");
            assert_eq!(attributes["x"].value, value, "{flags:?}");
            assert_eq!(attributes["x"].locked, locked, "{flags:?}");
        }
    }

    #[test]
    fn compatibility_mode_uses_canonical_names_and_rejects_invalid_values() {
        use acdc_parser::CompatibilityMode;
        let default = Cli::try_parse_from(["acdc-mcp"]).unwrap();
        assert_eq!(default.compatibility_mode, CompatibilityMode::Asciidoctor);
        for (name, expected) in [
            ("asciidoctor", CompatibilityMode::Asciidoctor),
            ("draft", CompatibilityMode::Draft),
        ] {
            let selected = Cli::try_parse_from(["acdc-mcp", "--compatibility-mode", name]).unwrap();
            assert_eq!(selected.compatibility_mode, expected);
        }
        for name in ["Draft", "", "other"] {
            let error = Cli::try_parse_from([
                "acdc-mcp",
                "--root",
                "/unreadable-unused-root",
                "--compatibility-mode",
                name,
            ])
            .unwrap_err();
            assert_eq!(error.kind(), clap::error::ErrorKind::ValueValidation);
        }
    }
}
