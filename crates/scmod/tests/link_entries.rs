use std::io::Cursor;
use zip::{ZipWriter, write::SimpleFileOptions};
#[test]
fn unix_symlink_archive_members_are_rejected_before_manifest_processing() {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    writer
        .add_symlink(
            "metadata/link",
            "../../victim",
            SimpleFileOptions::default(),
        )
        .unwrap();
    let bytes = writer.finish().unwrap();
    let error = scmod::read_manifest(bytes, &Default::default()).unwrap_err();
    assert_eq!(error.code, "invalid_zip");
}
