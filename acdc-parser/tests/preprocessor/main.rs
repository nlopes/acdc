//! Parser integration tests for preprocessor.

mod diagnostic_source_offsets;
mod front_matter;
#[cfg(feature = "network")]
mod http;
mod ifeval;
mod ifeval_quoted;
mod include_base_dir;
mod include_encoding;
mod include_indent_limit;
mod include_leveloffset;
mod include_max_depth;
mod include_missing_fallback;
mod include_remote_origin;
mod include_safe_server_confinement;
mod include_secure_mode;
mod include_source_provider;
mod include_tag_diagnostics;
mod include_uri_authority;
mod include_uri_classification;
mod include_uri_denied;
mod include_uri_network_disabled;
mod include_uri_recovery;
mod max_attribute_value_size;
mod preprocessed_conditionals;
mod recoverable_directives;
mod retained_source;
