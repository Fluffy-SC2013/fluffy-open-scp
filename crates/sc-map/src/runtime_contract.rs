//! Runtime requirements derived from compiled native city resources, not names
//! or the editor's transient selection. No executable or installation writes.
use dbpf::{Package, ResourceId};
use serde::{Deserialize, Serialize};
use std::io::Read;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct City {
    pub environment: u32,
    pub width: u32,
    pub height: u32,
}

/// These global rows are intentionally shared by expanded maps. Their decoded
/// payloads must be identical; differing shader/cache data is never compatible.
pub fn shared_resource(id: ResourceId) -> bool {
    (id.type_id == 0x0469a3f7 && [0x40212004, 0x40212005, 0x40212015].contains(&id.group))
        || (id.type_id == 0xea5118b0
            && (0x40804300..=0x40804302).contains(&id.group)
            && id.instance == 0x622b9cd7)
}

pub fn inspect(package: &Package) -> Result<Vec<City>, String> {
    let mut cities = Vec::new();
    for binding in sc_properties::region_bootstrap::catalog(package)? {
        for (uid, key) in binding.sites {
            if uid == "0" {
                continue;
            }
            let id = ResourceId {
                type_id: key.type_id,
                group: key.group,
                instance: key.instance,
            };
            let bytes = package
                .read(
                    package
                        .entry(id)
                        .ok_or("mapEditor.runtimeContractInvalid")?,
                )
                .map_err(|e| e.to_string())?;
            let mut decoder = flate2::read::GzDecoder::new(&bytes[..]);
            let mut header = [0; 16];
            decoder.read_exact(&mut header).map_err(|e| e.to_string())?;
            let addons = u32::from_be_bytes(header[12..16].try_into().unwrap());
            if addons > 256 {
                return Err("mapEditor.runtimeContractInvalid".into());
            }
            let mut tail = vec![0; addons as usize * 8 + 4];
            decoder.read_exact(&mut tail).map_err(|e| e.to_string())?;
            let environment = u32::from_be_bytes(tail[tail.len() - 4..].try_into().unwrap());
            let row = package
                .entries()
                .iter()
                .find(|e| e.id.type_id == 0x03e421f0 && e.id.group == environment)
                .ok_or("mapEditor.runtimeContractInvalid")?;
            let data = package.read(row).map_err(|e| e.to_string())?;
            let (width, height) = dimensions(&data)?;
            if width > 2048 || height > 2048 {
                cities.push(City {
                    environment,
                    width,
                    height,
                });
            }
        }
    }
    cities.sort();
    cities.dedup();
    Ok(cities)
}

fn dimensions(data: &[u8]) -> Result<(u32, u32), String> {
    if data.len() < 20 {
        return Err("mapEditor.runtimeContractInvalid".into());
    }
    let w = u32::from_be_bytes(data[4..8].try_into().unwrap());
    let h = u32::from_be_bytes(data[8..12].try_into().unwrap());
    let size = u32::from_be_bytes(data[16..20].try_into().unwrap()) as usize;
    if ![256, 512, 1024, 2048].contains(&w)
        || ![256, 512, 1024, 2048].contains(&h)
        || size != w as usize * h as usize * 2
        || data.len() != 20 + size
    {
        return Err("mapEditor.runtimeContractInvalid".into());
    }
    // The authored native contract is one F0 height sample every eight metres.
    Ok((w * 8, h * 8))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compiled_city_environment_and_dimensions_match_real_packages() {
        let Some(root) = std::env::var_os("OPENSCP_MAP_SOURCE_DIR") else {
            return;
        };
        for (name, environment) in [
            ("000_OpenSCP_LanZhou_8192_Desert.package", 0xD818B3A4),
            ("000_OpenSCP_HalfCoast_8192_Claim.package", 0xE11F2425),
        ] {
            let path = std::path::Path::new(&root).join(name);
            if !path.is_file() {
                continue;
            }
            let package = Package::open(path).unwrap();
            assert_eq!(
                inspect(&package).unwrap(),
                vec![City {
                    environment,
                    width: 8192,
                    height: 8192
                }]
            );
        }
    }
    #[test]
    fn dimensions_come_from_validated_city_payload() {
        for (n, meters) in [(256, 2048), (512, 4096), (1024, 8192), (2048, 16384)] {
            let mut data = vec![0; 20 + n * n * 2];
            data[4..8].copy_from_slice(&(n as u32).to_be_bytes());
            data[8..12].copy_from_slice(&(n as u32).to_be_bytes());
            data[16..20].copy_from_slice(&((n * n * 2) as u32).to_be_bytes());
            assert_eq!(dimensions(&data).unwrap(), (meters, meters));
            data.pop();
            assert!(dimensions(&data).is_err());
        }
    }
}
