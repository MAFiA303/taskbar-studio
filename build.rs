use std::env;
use std::fs;
use std::path::PathBuf;

// Emits a minimal COFF object file containing a Windows PE `.rsrc` section with:
// - RT_ICON (3) entries extracted from src/mafium.ico
// - RT_GROUP_ICON (14) ID 1 pointing to those icons (Explorer exe icon & LoadIcon(hInst, 1))
// - RT_MANIFEST (24) ID 1 from src/app.manifest (PerMonitorV2 DPI awareness + asInvoker)
// Zero external tools (rc.exe / windres) required!
fn main() {
    println!("cargo:rerun-if-changed=src/mafium.ico");
    println!("cargo:rerun-if-changed=src/app.manifest");
    // The resources and the DLL loaded by Explorer must match the target, even
    // when this build script runs on an x64 development machine.
    let (machine, addr32nb, tap) = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => (0x8664, 3, "TaskbarBackdropTap.dll"),
        "aarch64" => (0xAA64, 2, "TaskbarBackdropTap.arm64.dll"),
        arch => panic!("Unsupported Windows architecture: {arch}"),
    };
    println!("cargo:rerun-if-changed=src/{tap}");
    println!("cargo:rustc-env=TASKBAR_TAP_DLL={tap}");

    let ico = fs::read("src/mafium.ico").expect("src/mafium.ico missing");
    let manifest = fs::read("src/app.manifest").expect("src/app.manifest missing");

    let rsrc = build_rsrc_coff(&ico, &manifest, machine, addr32nb);
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
    let obj_path = out_dir.join("app_rsrc.o");
    fs::write(&obj_path, rsrc).expect("failed to write app_rsrc.o");
    println!("cargo:rustc-link-arg={}", obj_path.display());
}

fn push_u16(v: &mut Vec<u8>, x: u16) { v.extend_from_slice(&x.to_le_bytes()); }
fn push_u32(v: &mut Vec<u8>, x: u32) { v.extend_from_slice(&x.to_le_bytes()); }
fn align4(v: &mut Vec<u8>) { while v.len() % 4 != 0 { v.push(0); } }

fn build_rsrc_coff(ico: &[u8], manifest: &[u8], machine: u16, addr32nb: u16) -> Vec<u8> {
    // Parse ICO directory
    assert!(ico.len() >= 6 && u16::from_le_bytes([ico[2], ico[3]]) == 1, "invalid ico");
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut icon_blobs: Vec<&[u8]> = Vec::with_capacity(count);
    let mut grp_icon: Vec<u8> = Vec::with_capacity(6 + count * 14);
    grp_icon.extend_from_slice(&ico[0..6]);
    for i in 0..count {
        let base = 6 + i * 16;
        let bytes_in_res = u32::from_le_bytes([ico[base + 8], ico[base + 9], ico[base + 10], ico[base + 11]]) as usize;
        let img_off = u32::from_le_bytes([ico[base + 12], ico[base + 13], ico[base + 14], ico[base + 15]]) as usize;
        icon_blobs.push(&ico[img_off..img_off + bytes_in_res]);
        grp_icon.extend_from_slice(&ico[base..base + 12]);
        push_u16(&mut grp_icon, (i + 1) as u16); // RT_ICON resource ID (1-based)
    }

    // Resource tree: 3 types: RT_ICON (3), RT_GROUP_ICON (14), RT_MANIFEST (24)
    // Each leaf has a single language entry (0x0409).
    let mut types: Vec<(u32, Vec<(u32, Vec<u8>)>)> = Vec::new();
    let mut icons_vec = Vec::with_capacity(count);
    for (i, blob) in icon_blobs.iter().enumerate() {
        icons_vec.push(((i + 1) as u32, blob.to_vec()));
    }
    types.push((3, icons_vec));
    types.push((14, vec![(1, grp_icon)]));
    types.push((24, vec![(1, manifest.to_vec())]));

    // Build `.rsrc` raw bytes and track RVA relocation offsets (each IMAGE_RESOURCE_DATA_ENTRY.OffsetToData)
    let mut sec: Vec<u8> = Vec::new();

    // 1. Root directory (16 + 8 * num_types)
    let root_off = 0usize;
    let _ = root_off;
    sec.resize(16 + 8 * types.len(), 0);
    sec[14..16].copy_from_slice(&(types.len() as u16).to_le_bytes());

    let mut type_dir_offs = Vec::new();
    let mut name_dir_offs: Vec<Vec<usize>> = Vec::new();
    let mut data_entry_offs: Vec<Vec<usize>> = Vec::new();

    for (ti, (type_id, items)) in types.iter().enumerate() {
        let dir_off = sec.len();
        type_dir_offs.push(dir_off);
        // Write root entry
        let entry_pos = 16 + ti * 8;
        sec[entry_pos..entry_pos + 4].copy_from_slice(&type_id.to_le_bytes());
        sec[entry_pos + 4..entry_pos + 8].copy_from_slice(&(0x8000_0000u32 | dir_off as u32).to_le_bytes());
        // Allocate type directory
        sec.resize(dir_off + 16 + 8 * items.len(), 0);
        sec[dir_off + 14..dir_off + 16].copy_from_slice(&(items.len() as u16).to_le_bytes());
        name_dir_offs.push(vec![0; items.len()]);
        data_entry_offs.push(vec![0; items.len()]);
    }

    // 2. Language directories (1 entry each: lang = 0x0409)
    for (ti, (_, items)) in types.iter().enumerate() {
        for (ii, (res_id, _)) in items.iter().enumerate() {
            let lang_dir_off = sec.len();
            name_dir_offs[ti][ii] = lang_dir_off;
            let entry_pos = type_dir_offs[ti] + 16 + ii * 8;
            sec[entry_pos..entry_pos + 4].copy_from_slice(&res_id.to_le_bytes());
            sec[entry_pos + 4..entry_pos + 8].copy_from_slice(&(0x8000_0000u32 | lang_dir_off as u32).to_le_bytes());
            sec.resize(lang_dir_off + 16 + 8, 0);
            sec[lang_dir_off + 14..lang_dir_off + 16].copy_from_slice(&1u16.to_le_bytes());
        }
    }

    // 3. IMAGE_RESOURCE_DATA_ENTRY structs (16 bytes each)
    let mut reloc_offsets: Vec<u32> = Vec::new();
    for (ti, (_, items)) in types.iter().enumerate() {
        for (ii, (_, blob)) in items.iter().enumerate() {
            let de_off = sec.len();
            data_entry_offs[ti][ii] = de_off;
            let entry_pos = name_dir_offs[ti][ii] + 16;
            sec[entry_pos..entry_pos + 4].copy_from_slice(&0x0409u32.to_le_bytes());
            sec[entry_pos + 4..entry_pos + 8].copy_from_slice(&(de_off as u32).to_le_bytes());
            sec.resize(de_off + 16, 0);
            sec[de_off + 4..de_off + 8].copy_from_slice(&(blob.len() as u32).to_le_bytes());
            reloc_offsets.push(de_off as u32);
        }
    }

    // 4. Raw payload blobs (4-byte aligned)
    for (ti, (_, items)) in types.iter().enumerate() {
        for (ii, (_, blob)) in items.iter().enumerate() {
            align4(&mut sec);
            let data_off = sec.len() as u32;
            let de_off = data_entry_offs[ti][ii];
            sec[de_off..de_off + 4].copy_from_slice(&data_off.to_le_bytes());
            sec.extend_from_slice(blob);
        }
    }
    align4(&mut sec);

    // Wrap into a COFF object file:
    // - COFF header (20 bytes)
    // - 1 section header `.rsrc` (40 bytes)
    // - Section raw data
    // - Relocations (10 bytes each, type ADDR32NB, symbol 0 = `.rsrc`)
    // - Symbol table (1 symbol `.rsrc`, 18 bytes) + string table (4 bytes)
    let sec_data_off = 20 + 40;
    let reloc_off = sec_data_off + sec.len();
    let sym_off = reloc_off + reloc_offsets.len() * 10;

    let mut coff: Vec<u8> = Vec::with_capacity(sym_off + 22);
    // IMAGE_FILE_HEADER
    push_u16(&mut coff, machine);
    push_u16(&mut coff, 1);      // NumberOfSections
    push_u32(&mut coff, 0);      // TimeDateStamp
    push_u32(&mut coff, sym_off as u32);
    push_u32(&mut coff, 1);      // NumberOfSymbols
    push_u16(&mut coff, 0);      // SizeOfOptionalHeader
    push_u16(&mut coff, 0);      // Characteristics

    // IMAGE_SECTION_HEADER (`.rsrc\0\0\0`)
    coff.extend_from_slice(b".rsrc\0\0\0");
    push_u32(&mut coff, 0); // VirtualSize
    push_u32(&mut coff, 0); // VirtualAddress
    push_u32(&mut coff, sec.len() as u32);
    push_u32(&mut coff, sec_data_off as u32);
    push_u32(&mut coff, reloc_off as u32);
    push_u32(&mut coff, 0); // PointerToLinenumbers
    push_u16(&mut coff, reloc_offsets.len() as u16);
    push_u16(&mut coff, 0); // NumberOfLinenumbers
    push_u32(&mut coff, 0x4000_0040); // IMAGE_SCN_CNT_INITIALIZED_DATA | IMAGE_SCN_MEM_READ

    // Section raw data
    coff.extend_from_slice(&sec);

    // Relocations referencing symbol 0 (`.rsrc`)
    for rva_off in reloc_offsets {
        push_u32(&mut coff, rva_off);
        push_u32(&mut coff, 0); // SymbolTableIndex = 0
        push_u16(&mut coff, addr32nb);
    }

    // Symbol table: 1 static section symbol `.rsrc`
    coff.extend_from_slice(b".rsrc\0\0\0");
    push_u32(&mut coff, 0); // Value
    push_u16(&mut coff, 1); // SectionNumber (1-based)
    push_u16(&mut coff, 0); // Type
    coff.push(3);           // IMAGE_SYM_CLASS_STATIC
    coff.push(0);           // NumberOfAuxSymbols

    // Empty string table (4-byte length = 4)
    push_u32(&mut coff, 4);

    coff
}
