//! A physical driver's compile-time queue requirement survives shared API mode changes.
use ferrite_app::chan::{channel, ChanWrite, ChannelStore, NO_ZONE};
use ferrite_app::data::{Data, Event, NoData, Src};
use ferrite_app::slot::DEFAULT_CFG;
use ferrite_store::{block, sim::SimFlash, FlashStore, Nor, Result};
use ferrite_ui::text::Buf;

struct Queued(Option<SimFlash>);
impl Nor for Queued {
    const DEFERRED_WRITES: bool = true;
    fn read(&mut self, addr: u32, buf: &mut [u8]) -> Result { self.0.as_mut().unwrap().read(addr, buf) }
    fn start_program(&mut self, addr: u32, data: &[u8]) -> Result { self.0.as_mut().unwrap().start_program(addr, data) }
    fn start_erase(&mut self, addr: u32) -> Result { self.0.as_mut().unwrap().start_erase(addr) }
    fn busy(&mut self) -> Result<bool> { self.0.as_mut().unwrap().busy() }
    async fn pause() { SimFlash::pause().await; }
}

fn event(id: u32) -> Event {
    Event { src: Src::Pocsag, ago_s: 0, freq: 43_998_750, slot: 2, unread: true,
        id, x: 1200, y: 3, pos: None, name: Buf::new(), text: Buf::from(b"SYNTHETIC TEST") }
}

#[test]
fn required_queue_never_writes_from_submit_or_log() {
    let s = FlashStore::mount(Queued(Some(SimFlash::new())), NoData);
    let before = s.nor().0.as_ref().unwrap().ops;
    // No set_deferred(true) call is needed, and a generic caller cannot disable the driver requirement.
    s.set_deferred(false);
    let ch = channel(7, NO_ZONE, 14_500_000, "Queued", DEFAULT_CFG);
    assert!(s.apply(ChanWrite::Put { ch, from: None }));
    assert!(s.log(&event(42)));
    assert_eq!(s.nor().0.as_ref().unwrap().ops, before, "the caller performs no flash writes");
    assert!(s.by_num(7).is_none());
    assert_eq!(s.events(), 0);
    assert!(s.has_jobs() && !s.idle());
    while let Some(job) = s.next_job() { assert!(block(s.run(job))); }
    assert!(s.idle());
    assert_eq!(s.by_num(7).unwrap().0.rx, ch.rx);
    assert_eq!(s.events(), 1);
    assert_eq!(s.event(0).unwrap().id, 42);
}

#[test]
fn required_queue_refuses_overflow_without_falling_back_to_synchronous_writes() {
    let s = FlashStore::mount(Queued(Some(SimFlash::new())), NoData);
    let before = s.nor().0.as_ref().unwrap().ops;
    for id in 0..8 { assert!(s.log(&event(id))); }
    assert!(!s.log(&event(8)));
    assert_eq!(s.nor().0.as_ref().unwrap().ops, before);
    while let Some(job) = s.next_job() { assert!(block(s.run(job))); }
    assert_eq!(s.events(), 8);
    assert!(s.log(&event(8)), "space becomes available after the worker drains it");
}

#[test]
fn constant_empty_store_accepts_driver_before_mount() {
    let s = const { FlashStore::new(Queued(None), NoData) };
    *s.nor() = Queued(Some(SimFlash::new()));
    block(s.mount_async());
    assert!(s.first_boot());
    assert!(s.log(&event(42)));
    assert_eq!(s.events(), 0);
    while let Some(job) = s.next_job() { assert!(block(s.run(job))); }
    assert_eq!(s.event(0).unwrap().id, 42);
}
