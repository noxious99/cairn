use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid frontmatter: {0}")]
    Yaml(#[from] serde_yaml_ng::Error),

    #[error("index error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("no note matches '{0}'")]
    NotFound(String),

    #[error("'{query}' matches several notes:\n{candidates}")]
    Ambiguous { query: String, candidates: String },

    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Attach a path to an io::Error: `fs::read(&p).map_err(io_err(&p))?`
pub(crate) fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> Error + '_ {
    move |source| Error::Io {
        path: path.to_path_buf(),
        source,
    }
}
