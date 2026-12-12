/// Result for consumers composing multiple SDK codecs.
pub type Result<T> = std::result::Result<T, Error>;

/// Preserves the underlying codec error and its source chain.
/// Codec modules also expose their original, more specific result types.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[cfg(all(feature = "visual", feature = "save", feature = "properties"))]
    #[error(transparent)]
    City(#[from] crate::visual::city::Error),
    #[cfg(feature = "hdpack")]
    #[error(transparent)]
    HdPack(#[from] crate::hdpack::Error),
    #[cfg(feature = "visual")]
    #[error(transparent)]
    Visual(#[from] crate::visual::Error),
    #[cfg(feature = "protocol")]
    #[error(transparent)]
    Replay(#[from] crate::replay::Failure),
    #[cfg(feature = "launch")]
    #[error("launch: {0}")]
    Launch(#[from] sc_launch::Error),
    #[cfg(feature = "save")]
    #[error("save: {0}")]
    Save(#[from] sc_save::Error),
    #[cfg(feature = "distribution")]
    #[error("SCMOD: {0}")]
    Distribution(#[from] scmod::Error),
    #[cfg(feature = "protocol")]
    #[error("protocol: {0}")]
    Protocol(#[from] sc_protocol::Error),
    #[cfg(feature = "package")]
    #[error("manifest instance {instance:#018x} cannot fit the u32 DBPF identity")]
    InstanceOutOfRange { instance: u64 },
    #[cfg(feature = "package")]
    #[error("DBPF admission: {0}")]
    PackageAdmission(#[from] dbpf::MemoryParseError),
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[cfg(feature = "package")]
    #[error("DBPF read: {0}")]
    PackageRead(#[from] dbpf::Error),
    #[cfg(feature = "package")]
    #[error("DBPF write: {0}")]
    PackageWrite(#[from] dbpf::WriterError),
    #[cfg(feature = "package")]
    #[error("DBPF memory read: {0}")]
    PackageMemory(#[from] dbpf::MemoryReadError),
    #[cfg(feature = "package")]
    #[error("ERZ: {0}")]
    Erz(#[from] dbpf::ErzError),
    #[cfg(feature = "properties")]
    #[error("PROP: {0}")]
    Property(#[from] sc_properties::Error),
    #[cfg(feature = "rw4")]
    #[error("RW4: {0}")]
    Rw4(#[from] rw4::Error),
}

impl Error {
    /// Machine-readable category; callers translate presentation text.
    pub fn code(&self) -> &'static str {
        match self {
            #[cfg(all(feature = "visual", feature = "save", feature = "properties"))]
            Self::City(error) => error.code(),
            #[cfg(feature = "hdpack")]
            Self::HdPack(error) => error.code(),
            #[cfg(feature = "visual")]
            Self::Visual(error) => error.code(),
            #[cfg(feature = "protocol")]
            Self::Replay(error) => error.code(),
            #[cfg(feature = "launch")]
            Self::Launch(error) => error.code(),
            #[cfg(feature = "save")]
            Self::Save(error) => error.code(),
            #[cfg(feature = "distribution")]
            Self::Distribution(error) => error.code,
            #[cfg(feature = "protocol")]
            Self::Protocol(error) => error.code(),
            #[cfg(feature = "package")]
            Self::InstanceOutOfRange { .. } => "openscp.identity.instance_range",
            #[cfg(feature = "package")]
            Self::PackageAdmission(_) => "openscp.package.admission",
            Self::Io(_) => "openscp.io",
            #[cfg(feature = "package")]
            Self::PackageRead(_) => "openscp.package.read",
            #[cfg(feature = "package")]
            Self::PackageWrite(_) => "openscp.package.write",
            #[cfg(feature = "package")]
            Self::PackageMemory(_) => "openscp.package.memory",
            #[cfg(feature = "package")]
            Self::Erz(_) => "openscp.erz",
            #[cfg(feature = "properties")]
            Self::Property(_) => "openscp.property",
            #[cfg(feature = "rw4")]
            Self::Rw4(_) => "openscp.rw4",
        }
    }
}
