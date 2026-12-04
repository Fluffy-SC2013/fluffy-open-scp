use super::bank::*;
use super::pcm;
#[test]
fn native_stream_filename_contract() {
    let key = stream_resource_key(0x048D9C91, 0x00040001);
    assert_eq!(
        (key.type_id, key.group, key.instance),
        (0x0D9E5710, 0x40490000, 0x76389521)
    );
    assert_eq!(
        stream_resource_key(0x02D04489, 0x00040001).instance,
        0x47203465
    );
    assert_eq!(stream_resource_key(1, 0x00010001).type_id, 0x0C48D406);
}

fn fixture() -> Bank {
    let mut payload = Vec::new();
    for n in [0x00040001u32, 0, 10, 10, 0, 4] {
        payload.extend_from_slice(&n.to_le_bytes());
    }
    payload.push(0);
    payload.extend_from_slice(&[0, 0]);
    payload.extend_from_slice(&99u32.to_le_bytes());
    payload.extend_from_slice(&0u32.to_le_bytes());
    // Tail stands for opaque native settings in this bounded structural fixture.
    payload.extend_from_slice(&[0; 24]);
    let header = [65u32, 1, 0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    let index = [10u32, 0, 4]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    Bank {
        id: 1,
        chunks: vec![
            Chunk {
                tag: *b"BKHD",
                data: header,
            },
            Chunk {
                tag: *b"HIRC",
                data: vec![],
            },
            Chunk {
                tag: *b"DIDX",
                data: index,
            },
            Chunk {
                tag: *b"DATA",
                data: vec![1, 2, 3, 4],
            },
            Chunk {
                tag: *b"TEST",
                data: vec![8, 9],
            },
        ],
        objects: vec![Object {
            kind: 2,
            id: 20,
            payload,
        }],
    }
}
#[test]
fn replace_pcm_preserves_unknown_chunks_and_node_settings() {
    let mut bank = fixture();
    let original = bank.objects[0].payload[25..].to_vec();
    let pcm = pcm::encode(&[0; 16], 1, 48000).unwrap();
    bank.replace_pcm(10, &pcm).unwrap();
    let parsed = Bank::parse(&bank.encode().unwrap()).unwrap();
    assert_eq!(parsed.media_bytes(10).unwrap(), pcm);
    assert_eq!(parsed.objects[0].payload[25..], original);
    assert_eq!(parsed.chunks.last().unwrap().data, [8, 9]);
    assert_eq!(
        parsed.describe(&parsed.objects[0]).unwrap().sources[0].plugin,
        0x00010001
    );
}
#[test]
fn rejects_bad_ranges_versions_and_truncation() {
    let bank = fixture();
    let bytes = bank.encode().unwrap();
    for n in 0..20 {
        assert!(Bank::parse(&bytes[..n]).is_err());
    }
    let mut bad = bank.clone();
    bad.chunks[0].data[..4].copy_from_slice(&66u32.to_le_bytes());
    assert!(bad.encode().is_err());
    let mut bad = bank;
    bad.chunks[2].data[4..8].copy_from_slice(&99u32.to_le_bytes());
    assert!(bad.encode().is_err());
}

#[test]
fn split_bank_media_and_source_definition_both_accept_pcm_update() {
    let bank = fixture();
    let wem = pcm::encode(&[0; 16], 1, 48000).unwrap();
    let mut definitions = bank.clone();
    definitions
        .chunks
        .retain(|c| !matches!(&c.tag, b"DIDX" | b"DATA"));
    definitions.replace_pcm(10, &wem).unwrap();
    let d = definitions.describe(&definitions.objects[0]).unwrap();
    assert_eq!(d.sources[0].memory_size as usize, wem.len());
    let mut media = bank;
    media.objects.clear();
    media.chunks.retain(|c| &c.tag != b"HIRC");
    media.replace_pcm(10, &wem).unwrap();
    assert_eq!(media.media_bytes(10).unwrap(), wem);
}
#[test]
fn author_new_bank_and_event_pair_without_changing_template() {
    let bank = fixture();
    let before = bank.encode().unwrap();
    let wem = pcm::encode(&[0; 8], 1, 48000).unwrap();
    let (authored, bus) =
        Bank::author_pcm(&bank, 20, [100, 101, 102, 103, 104, 105], &wem).unwrap();
    assert_eq!(bus, 99);
    assert_eq!(bank.encode().unwrap(), before);
    assert_eq!(authored.media_bytes(101).unwrap(), wem);
    let objects = authored.describe_all().unwrap();
    assert_eq!(
        objects.iter().find(|o| o.id == 103).unwrap().references,
        [105]
    );
    assert_eq!(
        objects.iter().find(|o| o.id == 105).unwrap().references,
        [102]
    );
    assert_eq!(
        objects.iter().find(|o| o.id == 104).unwrap().references,
        [106]
    );
    assert!(Bank::author_pcm(&bank, 20, [100, 100, 102, 103, 104, 105], &wem).is_err());
}
