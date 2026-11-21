//! Render explicitly registered diagram styles into ordinary acdc image blocks.

use std::{
    borrow::Cow,
    fs, io,
    path::{Component, Path, PathBuf},
};

use acdc_parser::{
    DocumentAttributeValue, SafeMode, Substitution,
    ast::{AttributeValueRef, AttributesRef},
    extensions::{BlockBuilder, BlockStyle, RawBlockContext, RawBlockInput},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

mod asset;
mod tikz;
mod wavedrom_cli;

use asset::Format;
pub use tikz::tikz;

/// Directories used by a converter to resolve relative image references.
#[derive(Clone, Copy, Debug)]
pub struct OutputDirectories<'a> {
    linked: &'a Path,
    embedded: &'a Path,
}

impl<'a> OutputDirectories<'a> {
    /// Linked images resolve from the converted file. Embedded HTML images
    /// are read relative to the input document.
    #[must_use]
    pub const fn new(linked: &'a Path, embedded: &'a Path) -> Self {
        Self { linked, embedded }
    }
}

impl<'a, P: AsRef<Path> + ?Sized> From<&'a P> for OutputDirectories<'a> {
    fn from(dir: &'a P) -> Self {
        Self::new(dir.as_ref(), dir.as_ref())
    }
}

/// Register the `wavedrom` style for listing and literal blocks with a trusted renderer and an
/// existing output directory (the directory containing the converted document).
/// The caller installs the returned style in its registry. Rendering requires
/// [`SafeMode::Unsafe`]. The body is verbatim unless its `subs` setting enables attributes.
///
/// # Errors
/// Returns an error if either path cannot be resolved or has the wrong file type.
pub fn wavedrom<'a>(
    tool: &Path,
    output_dir: impl Into<OutputDirectories<'a>>,
) -> io::Result<BlockStyle> {
    let tool = executable(tool.canonicalize()?)?;
    style("WaveDrom", output_dir.into(), move |root, input| {
        render(&tool, root, input)
    })
}

fn executable(tool: PathBuf) -> io::Result<PathBuf> {
    if !tool.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("expected an executable file at {}", tool.display()),
        ));
    }
    Ok(tool)
}

fn style<F>(
    label: &'static str,
    output_dir: OutputDirectories<'_>,
    render: F,
) -> io::Result<BlockStyle>
where
    F: Fn(OutputDirectories<'_>, &RawBlockInput<'_>) -> Result<BlockBuilder, String>
        + Clone
        + Send
        + Sync
        + 'static,
{
    let directory = |path: &Path| {
        let root = path.canonicalize()?;
        if root.is_dir() {
            Ok(root)
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("expected an output directory at {}", path.display()),
            ))
        }
    };
    let linked = directory(output_dir.linked)?;
    let embedded = (output_dir.embedded != output_dir.linked)
        .then(|| directory(output_dir.embedded))
        .transpose()?;
    Ok(BlockStyle::raw_with_factory(
        label.to_ascii_lowercase(),
        [RawBlockContext::Listing, RawBlockContext::Literal],
        move || {
            let linked = linked.clone();
            let embedded = embedded.clone();
            let render = render.clone();
            move |mut input: RawBlockInput<'_>| {
                if input
                    .document_attributes
                    .get("safe-mode-name")
                    .and_then(DocumentAttributeValue::text)
                    != Some(SafeMode::Unsafe.to_string().as_str())
                {
                    return Err(format!(
                        "{label} requires unsafe mode to run the configured executable"
                    )
                    .into());
                }
                let roots = OutputDirectories::new(&linked, embedded.as_deref().unwrap_or(&linked));
                match render(roots, &input) {
                    Ok(image) => Ok(Some(image)),
                    Err(error) if abort_on_error(&input, label) => Err(error.into()),
                    Err(error) => {
                        let message = format!("Failed to generate image: {error}");
                        // The renderer already received its requested substitutions.
                        // Display that source with ordinary listing escaping.
                        let listing =
                            BlockBuilder::listing(format!("{message}\n{}", diagram_source(&input)))
                                .without_attribute("subs");
                        input.warn(message);
                        Ok(Some(listing))
                    }
                }
            }
        },
    )
    .with_positional_attributes(["target", "format"]))
}

fn abort_on_error(input: &RawBlockInput<'_>, label: &str) -> bool {
    let attrs = input.document_attributes;
    argument(input.attributes(), "on-error")
        .or_else(|| {
            attrs
                .get(&format!("{}-on-error", label.to_ascii_lowercase()))
                .and_then(DocumentAttributeValue::text)
        })
        .or_else(|| {
            attrs
                .get("diagram-on-error")
                .and_then(DocumentAttributeValue::text)
        })
        == Some("abort")
}

fn diagram_source<'a>(input: &RawBlockInput<'a>) -> Cow<'a, str> {
    let substitutions = match input.attributes().get("subs") {
        Some(AttributeValueRef::Substitutions(spec)) => spec.resolve(Substitution::VERBATIM),
        _ => Substitution::VERBATIM.to_vec(),
    };
    if substitutions.contains(&Substitution::Attributes) {
        let attrs = input.document_attributes;
        attrs.substitute_attributes(input.body)
    } else {
        Cow::Borrowed(input.body)
    }
}

fn requested_format<'a>(
    input: &RawBlockInput<'a>,
    adapter_attribute: &str,
) -> Option<Cow<'a, str>> {
    let attrs = input.document_attributes;
    argument(input.attributes(), "format")
        .map(Cow::Borrowed)
        .or_else(|| {
            attrs
                .get(adapter_attribute)
                .or_else(|| attrs.get("diagram-format"))
                .map(|value| Cow::Borrowed(value.text().unwrap_or_default()))
        })
}

/// A named or bound positional text value from a block's attribute list.
fn argument<'a>(attributes: AttributesRef<'a>, name: &str) -> Option<&'a str> {
    attributes.get(name).and_then(AttributeValueRef::as_str)
}

/// Whether the block's `opts` attribute lists `option`.
fn has_option(input: &RawBlockInput<'_>, option: &str) -> bool {
    matches!(
        input.attributes().get("opts"),
        Some(AttributeValueRef::Tokens(tokens)) if tokens.contains(option)
    )
}

fn render(
    tool: &Path,
    root: OutputDirectories<'_>,
    input: &RawBlockInput<'_>,
) -> Result<BlockBuilder, String> {
    let attrs = input.document_attributes;
    let args = input.attributes();
    if args.contains("wavedrom") || attrs.get("wavedrom").is_some() {
        return Err("set the WaveDrom executable when registering the style".into());
    }
    let format = match requested_format(input, "wavedrom-format").as_deref() {
        Some("png") => Format::Png,
        None | Some("svg") => Format::Svg,
        Some(other) => {
            return Err(format!(
                "unsupported WaveDrom format '{other}' (expected svg or png)"
            ));
        }
    };
    let source = diagram_source(input);
    image(
        "wavedrom",
        root,
        input,
        format,
        &source,
        |scratch, output| wavedrom_cli::render(tool, &source, format, scratch, output),
    )
}

fn image(
    name: &str,
    roots: OutputDirectories<'_>,
    input: &RawBlockInput<'_>,
    format: Format,
    source: &str,
    generate: impl FnOnce(&Path, &Path) -> io::Result<()>,
) -> Result<BlockBuilder, String> {
    let attrs = input.document_attributes;
    let args = input.attributes();
    if attrs.get("imagesoutdir").is_some() {
        return Err(format!(
            "{name} writes relative to the caller's output directory; imagesoutdir is unsupported"
        ));
    }
    let target = argument(args, "target").unwrap_or_default();
    let image_target = if target.is_empty() {
        let digest = Sha256::digest(source.as_bytes());
        format!(
            "{name}-{}.{}",
            URL_SAFE_NO_PAD.encode(digest),
            format.extension()
        )
    } else {
        if !target.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        }) {
            return Err(format!(
                "{name} target must be a relative path with nonempty segments containing only ASCII letters, digits, hyphens, or underscores"
            ));
        }
        format!("{target}.{}", format.extension())
    };
    let images = attrs
        .get("imagesdir")
        .and_then(DocumentAttributeValue::text)
        .unwrap_or_default();
    let embedded = attrs
        .get("backend")
        .and_then(DocumentAttributeValue::text)
        .is_some_and(|name| name.starts_with("html"))
        && (attrs.get("data-uri").is_some()
            || (format == Format::Svg && has_option(input, "inline")));
    let root = if embedded {
        roots.embedded
    } else {
        roots.linked
    };
    let dir =
        image_directory(root.to_owned(), images).map_err(|e| format!("{name} imagesdir: {e}"))?;
    let (parent, filename) = image_target.rsplit_once('/').unwrap_or(("", &image_target));
    let dir = image_directory(dir, parent).map_err(|e| format!("{name} target: {e}"))?;
    asset::publish(&dir, filename, format, generate).map_err(|e| format!("{name}: {e}"))?;
    let image = BlockBuilder::image(image_target);
    Ok(if target.is_empty() {
        image.with_default_attributes("alt=Diagram")
    } else {
        image
    })
}

// The HTML image reference already includes the source-position imagesdir.
// Keep the builder target relative to it and place the asset beneath the output root.
fn image_directory(mut dir: PathBuf, relative: &str) -> io::Result<PathBuf> {
    if relative.contains([':', '\\', '#', '?', '%']) {
        return Err(io::Error::other("expected a local relative directory"));
    }
    let path = Path::new(relative);
    for component in path.components() {
        match component {
            Component::CurDir => continue,
            Component::Normal(name) => dir.push(name),
            Component::Prefix(_) | Component::RootDir | Component::ParentDir => {
                return Err(io::Error::other("expected a local relative directory"));
            }
        }
        match fs::create_dir(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if !fs::symlink_metadata(&dir)?.file_type().is_dir() {
                    return Err(io::Error::other("path must contain only real directories"));
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(dir)
}
