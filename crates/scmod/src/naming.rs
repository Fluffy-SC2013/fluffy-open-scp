use crate::Sha256Digest;

/// Type-independent native load order. Lower numeric priorities load first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageNaming {
    ContentAddressed,
    Priority(u16),
    LegacyMap,
    LegacyPictureFilter,
}
impl PackageNaming {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "content-addressed" => Some(Self::ContentAddressed),
            "openscp.map-resource-priority-v1" => Some(Self::LegacyMap),
            "openscp.picture-filter-priority-v1" => Some(Self::LegacyPictureFilter),
            _ => {
                let number = value.strip_prefix("priority:")?;
                if number.is_empty()
                    || number.len() > 5
                    || !number.bytes().all(|b| b.is_ascii_digit())
                {
                    return None;
                }
                number.parse().ok().map(Self::Priority)
            }
        }
    }
    pub fn file_name(self, digest: &Sha256Digest) -> String {
        match self {
            Self::ContentAddressed => digest.package_name(),
            Self::Priority(rank) => format!("000_{rank:05}_{}", digest.package_name()),
            Self::LegacyMap => format!("000_0_Map_{}", digest.package_name()),
            Self::LegacyPictureFilter => format!("000_0_PictureFilters_{}", digest.package_name()),
        }
    }
}
