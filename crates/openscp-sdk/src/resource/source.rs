use crate::package::{self, IndexEntry, MemoryPackage, Package};
/// The host admits one immutable revision and chooses its place in mount order.
pub trait PackageSource {
    fn entries(&self) -> &[IndexEntry];
    fn stored(&self, entry: &IndexEntry) -> package::Result<&[u8]>;
}

impl PackageSource for Package {
    fn entries(&self) -> &[IndexEntry] {
        self.entries()
    }
    fn stored(&self, entry: &IndexEntry) -> package::Result<&[u8]> {
        self.read_raw(entry)
    }
}
impl PackageSource for MemoryPackage<'_> {
    fn entries(&self) -> &[IndexEntry] {
        self.entries()
    }
    fn stored(&self, entry: &IndexEntry) -> package::Result<&[u8]> {
        self.read_raw(entry)
    }
}
