use super::*;
use rackforge_resource_api::{BindSelectionRequest, BrowseGrantRequest, ResourceBrowser};
use std::{fs, path::PathBuf};

struct Fixture {
    root: PathBuf,
    grant: String,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Fixture {
    fn new(write: impl FnOnce(&mut ZipWriter<File>)) -> Self {
        let root =
            std::env::temp_dir().join(format!("rf-archive-test-{}", random_handle().unwrap()));
        fs::create_dir(&root).unwrap();
        let zip = root.join("collection.ZIP");
        let mut writer = ZipWriter::new(File::create_new(&zip).unwrap());
        write(&mut writer);
        writer.finish().unwrap();
        let browser = NativeResourceBrowser::new_persistent([], root.join("grants.json")).unwrap();
        let selection = browser.register_native_selection(zip).unwrap();
        let grant = browser
            .bind_selection(
                &BindSelectionRequest {
                    resource_id: "user-soundfont".into(),
                    plugin_id: "test".into(),
                    selection_id: selection.selection_id,
                },
                ResourceEntryKind::File,
            )
            .unwrap()
            .grant_id;
        Self { root, grant }
    }
    fn browser(&self) -> NativeResourceBrowser {
        NativeResourceBrowser::new_persistent([], self.root.join("grants.json")).unwrap()
    }
    fn entries(&self) -> Result<Vec<GrantedResourceEntry>> {
        self.browser().grant_entries(&BrowseGrantRequest {
            plugin_id: "test".into(),
            grant_id: self.grant.clone(),
            parent_id: Some("zip-banks".into()),
        })
    }
    fn request(&self, id: &str) -> LoadGrantedResourceRequest {
        LoadGrantedResourceRequest {
            plugin_id: "test".into(),
            instance_id: "synth".into(),
            target_resource_id: "user-soundfont".into(),
            grant_id: self.grant.clone(),
            entry_id: Some(id.into()),
            persist: true,
            preview: false,
            bundle: None,
        }
    }
}
fn add(zip: &mut ZipWriter<File>, name: &str, bytes: &[u8]) {
    zip.start_file(
        name,
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(bytes).unwrap();
}
#[test]
fn distinct_bank_handles_survive_restart_and_only_stage_the_selected_file() {
    let fixture = Fixture::new(|zip| {
        add(zip, "pianos/Bank.SF2", b"piano");
        add(zip, "leads/Bank.sf2", b"lead");
        add(zip, "strings.rfbank", b"rf");
        add(zip, "__MACOSX/._bad.sf2", b"ignored");
        add(zip, "manual.txt", b"manual");
    });
    let entries = fixture.entries().unwrap();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries, fixture.entries().unwrap());
    for (entry, expected) in entries.iter().zip([b"lead".as_slice(), b"piano", b"rf"]) {
        let browser = fixture.browser();
        let mut request = fixture.request(&entry.id);
        let file = browser.prepare_resource(&request).unwrap();
        let path = file.path().to_owned();
        assert_eq!(fs::read(&path).unwrap(), expected);
        drop(file);
        assert!(!path.exists());
        request.plugin_id = "other".into();
        assert!(browser.prepare_resource(&request).is_err());
    }
    assert!(
        fixture
            .browser()
            .prepare_resource(&fixture.request("zip-bank-4-invalid"))
            .is_err()
    );
    assert!(fixture.root.join("collection.ZIP").exists());
}
#[test]
fn only_the_selected_kontakt_map_and_sibling_samples_are_packaged() {
    let fixture = Fixture::new(|zip| {
        add(zip, "Kit/A.NKI", b"map");
        add(zip, "Kit/A Samples/1.ncw", b"sample");
        add(zip, "Kit/B.nki", b"other");
        add(zip, "Kit/B Samples/1.ncw", b"other sample");
    });
    let file = fixture
        .browser()
        .prepare_resource(&fixture.request(&fixture.entries().unwrap()[0].id))
        .unwrap();
    let bank = ZipArchive::new(File::open(file.path()).unwrap()).unwrap();
    assert_eq!(
        bank.file_names().collect::<BTreeSet<_>>(),
        BTreeSet::from(["Kit/A.NKI", "Kit/A Samples/1.ncw"])
    );
}
#[test]
fn ambiguous_and_unsafe_names_are_rejected() {
    for name in ["../bad.sf2", "folder/../bad.sf2", "C:/bad.sf2", "a.SF2"] {
        let fixture = Fixture::new(|zip| {
            add(zip, "A.sf2", b"one");
            add(zip, name, b"two");
        });
        assert!(fixture.entries().is_err(), "{name}");
    }
}

#[test]
#[ignore = "set RF_ARCHIVE_TEST_BANKS to a directory of prepared banks"]
fn a_large_collection_round_trips_every_private_bank_independently() {
    let folder = PathBuf::from(std::env::var_os("RF_ARCHIVE_TEST_BANKS").unwrap());
    let fixture = Fixture::new(|zip| {
        for entry in fs::read_dir(&folder).unwrap().flatten() {
            if entry.path().extension().is_some_and(|ext| ext == "rfbank") {
                zip.start_file(
                    entry.file_name().to_str().unwrap(),
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
                )
                .unwrap();
                io::copy(&mut File::open(entry.path()).unwrap(), zip).unwrap();
            }
        }
    });
    let bytes = fs::metadata(fixture.root.join("collection.ZIP"))
        .unwrap()
        .len();
    assert!(bytes > 128 * 1_048_576);
    let entries = fixture.entries().unwrap();
    eprintln!("{} bytes, {} banks", bytes, entries.len());
    for entry in entries {
        let file = fixture
            .browser()
            .prepare_resource(&fixture.request(&entry.id))
            .unwrap();
        assert!(fs::read(file.path()).unwrap() == fs::read(folder.join(entry.name)).unwrap());
    }
}
