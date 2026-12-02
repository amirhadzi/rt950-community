use ferrite_app::{data::NoData, screens::alert::AlertInfo, settings::Settings, App};
use ferrite_core::layout::SETTINGS;
use ferrite_store::{sim::SimFlash, FlashStore};

#[test]
fn callsign_is_seeded_only_on_an_erased_settings_journal() {
    let mut store = FlashStore::mount(SimFlash::new(), NoData);
    let mut initial = Settings::DEFAULT;
    assert!(!store.load_settings(&mut initial));
    assert_eq!(initial.callsign.as_bytes(), Settings::PROFILE_CALLSIGN);

    // A partially written settings area has no usable record, but already belongs to a radio.
    let mut image = store.into_parts().0.image();
    image[SETTINGS.start as usize + 96] = 0;
    store = FlashStore::mount(SimFlash::from_image(&image), NoData);
    let mut damaged = Settings::DEFAULT;
    assert!(!store.load_settings(&mut damaged));
    assert!(damaged.callsign.is_empty());

    // Existing identity and an intentional empty callsign both survive a reboot.
    for call in [b"TEST/1".as_slice(), b""] {
        let mut saved = Settings::DEFAULT;
        saved.set_callsign(call);
        saved.owner[0].set(b"Operator");
        let app = App::new(Box::leak(Box::new(saved)), Box::leak(Box::new(AlertInfo::NONE)));
        let mut store = FlashStore::mount(SimFlash::new(), NoData);
        assert!(store.save(&app));
        let store = FlashStore::mount(store.into_parts().0, NoData);
        let mut loaded = Settings::DEFAULT;
        assert!(store.load_settings(&mut loaded));
        assert_eq!(loaded.callsign.as_bytes(), call);
        assert_eq!(loaded.owner[0].as_bytes(), b"Operator");
    }
}
