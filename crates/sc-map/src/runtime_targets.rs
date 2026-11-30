//! Complete the retail runtime RenderScript family (05), alongside authored 15.
//! LoadRenderers: kGroupRenderers = 0x40212005, dev decompile line 449924.
//! The previous surface package patched only 15, leaving a zero readback stride.
use dbpf::{OverlayEntry, Package, ResourceId};
use sha2::{Digest,Sha256};

const WIDTHS:[(usize,u32);17]=[
    (0xc93,512),(0xcd0,512),(0xd05,1024),(0xd3b,1024),(0xd73,1024),
    (0xdaa,1024),(0xde4,512),(0xe1e,256),(0xe58,128),(0xe92,64),
    (0xecc,32),(0xf09,512),(0xf46,256),(0xf83,128),(0xff0,1024),(0x1027,1024),(0x153d,2048),
];

pub fn complete(app:&Package,frozen_surface:&[u8])->Result<Vec<u8>,String> {
    let frozen=dbpf::memory::entries(frozen_surface).map_err(|e|e.to_string())?;
    let mut rows:Vec<OverlayEntry>=frozen.iter().map(|r|OverlayEntry::new(r.id,r.data.clone())).collect();
    for quality in 0..4 {
        let key=ResourceId{type_id:0x0469a3f7,group:0x40212005,instance:quality};
        let raw=app.read(app.entry(key).ok_or("Missing retail runtime RT family")?).map_err(|e|e.to_string())?;
        let expected=if quality==0 {"5fa00d7cb68eb74f2050363960b093b384a4638ad4bf0f074965a25f9fd2d6ae"} else {"a86d923ac6e41762cd7b49924fe4a680ad6679c006b1e4ae1071a80056813c6a"};
        if format!("{:x}",Sha256::digest(&raw))!=expected {return Err("Unsupported runtime RenderScript revision".into());}
        let mut data=raw.clone();
        for (offset,width) in WIDTHS {for axis in 0..2 {let at=offset+axis*4;data[at..at+4].copy_from_slice(&width.to_be_bytes());}}
        validate(&data,1024)?;
        // Only dimensions may differ. Shader programs and existing surface rows stay unchanged.
        let mut restored=data.clone();
        for (offset,_) in WIDTHS {restored[offset..offset+8].copy_from_slice(&raw[offset..offset+8]);}
        if restored!=raw || rows.iter().any(|r|r.id==key) {return Err("Runtime RT patch conflict".into());}
        rows.push(OverlayEntry::new(key,data));
    }
    let bytes=crate::half_coast::write_overlay(&rows)?;
    let readback=dbpf::memory::entries(&bytes).map_err(|e|e.to_string())?;
    if rows.len()!=readback.len() || rows.iter().any(|r|!readback.iter().any(|x|x.id==r.id && x.data==r.data)) {return Err("Runtime surface readback failed".into());}
    Ok(bytes)
}

pub fn validate(data:&[u8],physics_side:u32)->Result<(),String> {
    let find=|name:&[u8]|->Result<usize,String>{
        let matches:Vec<_>=data.windows(name.len()).enumerate().filter(|(i,s)|*s==name && *i>=4 && data[*i-4..*i]==(name.len() as u32).to_be_bytes()).map(|(i,_)|i).collect();
        if matches.len()!=1 {return Err("Ambiguous runtime render target".into());}Ok(matches[0]+name.len()+16)
    };
    for name in [b"controlMapRT".as_slice(),b"controlMapRT2",b"controlMap4Cpu"] {
        let at=find(name)?;
        let word=|at|data.get(at..at+4).and_then(|v|v.try_into().ok()).map(u32::from_be_bytes).ok_or("Truncated RT size".to_string());
        let (w,h)=(word(at)?,word(at+4)?);
        if physics_side==0 || w<physics_side || w!=h || w%physics_side!=0 {return Err("Runtime control / physics sampling stride is invalid".into());}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_the_observed_512_control_for_1024_collision_grid() {
        let mut data=Vec::new();
        for name in [b"controlMapRT".as_slice(),b"controlMapRT2",b"controlMap4Cpu"] {
            data.extend((name.len() as u32).to_be_bytes());data.extend(name);data.extend([0u8;16]);data.extend(512u32.to_be_bytes());data.extend(512u32.to_be_bytes());
        }
        assert!(validate(&data,1024).is_err());assert!(validate(&data,512).is_ok());
    }
}
