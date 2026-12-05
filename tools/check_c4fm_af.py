"""Exercise the actual bounded AF handler and DigitalRx transition arm on a host.

The existing speech_route hardware qualification is mocked as a permission input;
the source/mode/level checks, invalidation order and session reset are production
code. No hardware, received samples or private fixtures are required.
"""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MODEL = r'''
#![allow(dead_code)]
extern crate self as ferrite_core;
thread_local! { static TRACE: std::cell::RefCell<Vec<(&'static str,u8)>> = const { std::cell::RefCell::new(Vec::new()) }; }
fn trace(s: &'static str, n: u8) { TRACE.with(|t|t.borrow_mut().push((s,n))); }
fn take() -> Vec<(&'static str,u8)> { TRACE.with(|t| std::mem::take(&mut *t.borrow_mut())) }
pub mod digital {
    #[derive(Clone,Copy,PartialEq,Debug)] pub enum RxMode { Dstar, C4fm }
    #[path=@@STATE@@] pub mod af;
}
pub mod audioout { pub fn slot_source(s:u8,f:u32)->u32 {(f<<2)|u32::from(s)} }
pub mod tasks { pub mod hf_digital { pub fn set_source(v:Option<()>) { assert!(v.is_none());crate::trace("invalidate",0); } } }
mod radio {
    use super::*;
    use digital::{af,RxMode};
    const SLOTS:usize=3;
    fn now_ms()->u64 {0}
    #[derive(Clone,Copy)] struct Slot(u32);
    impl Slot {fn rx_freq(&self)->u32 {self.0}}
    struct Path(bool); impl Path {fn keyed(&self)->Option<()> {self.0.then_some(())}}
    struct Save;impl Save {fn activity(&mut self,_:u64){}}
    struct Radio {digital_rx:u32,digital_mode:RxMode,active:u8,route:bool,path:Path,save:Save,slots:[Slot;3]}
    impl Radio {
        fn speech_route(&mut self)->bool {self.route && !self.path.0}
        fn speech_cancel(&mut self,ptt:bool) {assert!(!ptt);trace("cancel",0);}
        fn retune(&mut self,s:u8) {trace("retune",s);trace("chosen",af::chosen().unwrap_or(255));}
        async fn apply(&mut self,_:()) {}
        async fn request(&mut self,source:u32,mode:RxMode) { @@TRANSITION@@ }
    }
    #[path=@@HANDLER@@] mod handler;
    fn complete(f:impl std::future::Future<Output=()>) {
        let w=std::task::Waker::noop();let mut cx=std::task::Context::from_waker(w);
        assert!(std::pin::pin!(f).as_mut().poll(&mut cx).is_ready());
    }
    pub fn run() {
        let source=audioout::slot_source(0,14500000);
        let mut r=Radio{digital_rx:source,digital_mode:RxMode::C4fm,active:0,route:true,path:Path(false),save:Save,slots:[Slot(14500000),Slot(43300000),Slot(14400000)]};
        for level in 0..=15 {
            af::session(true);r.c4fm_af(source,level);
            assert_eq!(take(),[("cancel",0),("invalidate",0),("retune",0),("chosen",level)]);
            assert_eq!(af::chosen(),Some(level));
        }
        for level in 16..=255 {r.c4fm_af(source,level);assert!(take().is_empty());assert_eq!(af::chosen(),Some(15));}
        for bad in [0,source^1,source+4] {r.c4fm_af(bad,3);assert!(take().is_empty());assert_eq!(af::chosen(),Some(15));}
        r.digital_mode=RxMode::Dstar;r.c4fm_af(source,3);assert!(take().is_empty());
        r.digital_mode=RxMode::C4fm;r.route=false;r.c4fm_af(source,3);assert!(take().is_empty());
        r.route=true;r.path.0=true;r.c4fm_af(source,3);assert!(take().is_empty());r.path.0=false;
        assert_eq!(af::chosen(),Some(15));
        complete(r.request(source,RxMode::C4fm));assert!(take().is_empty());assert_eq!(af::chosen(),Some(15));
        complete(r.request(source,RxMode::Dstar));assert_eq!(af::chosen(),None);assert_eq!(take(),[("invalidate",0),("retune",0),("chosen",255)]);
        complete(r.request(source,RxMode::C4fm));assert_eq!(af::chosen(),Some(af::DEFAULT));assert_eq!(take(),[("invalidate",0),("retune",0),("chosen",af::DEFAULT)]);
        assert!(af::choose(2));complete(r.request(0,RxMode::Dstar));assert_eq!(af::chosen(),None);take();
        complete(r.request(source,RxMode::C4fm));assert_eq!(af::chosen(),Some(af::DEFAULT));take();
        assert!(af::choose(0));let other=audioout::slot_source(1,43300000);
        complete(r.request(other,RxMode::C4fm));assert_eq!(af::chosen(),Some(af::DEFAULT));assert_eq!(take(),[("invalidate",0),("retune",0),("chosen",af::DEFAULT),("retune",1),("chosen",af::DEFAULT)]);
        r.path.0=true;complete(r.request(0,RxMode::Dstar));assert_eq!(af::chosen(),None);assert_eq!(take(),[("invalidate",0)]);
    }
}
fn main(){radio::run();println!("AF owner checks passed: bounds, stale source, mode, idle permission, invalidation order and actual session transitions");}
'''


def block(source, marker):
    start = source.index(marker) + len(marker)
    depth, end = 1, start
    while depth:
        if source[end] == "{": depth += 1
        elif source[end] == "}": depth -= 1
        end += 1
    return source[start:end-1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source", type=Path, default=ROOT / "overlay")
    args = parser.parse_args()
    state = args.source / "crates/ferrite-core/src/digital/af.rs"
    handler = args.source / "firmware/src/tasks/radio/af.rs"
    commands = args.source / "firmware/src/tasks/radio/cmd.rs"
    transition = block(commands.read_text(), "RadioCmd::DigitalRx { source, mode } => {")
    model = MODEL.replace("@@STATE@@", json.dumps(str(state.resolve()))).replace("@@HANDLER@@", json.dumps(str(handler.resolve()))).replace("@@TRANSITION@@", transition)
    with tempfile.TemporaryDirectory(prefix="c4fm-af-") as folder:
        path = Path(folder) / "model.rs"
        path.write_text(model)
        exe = path.with_suffix("")
        subprocess.run(["rustup", "run", "nightly-2026-10-01", "rustc", "--edition=2024", "--cfg", 'feature="c4fm-speech"', "--cfg", 'feature="rx-audio-probe"', str(path), "-o", str(exe)], check=True)
        subprocess.run([str(exe)], check=True)
    print(json.dumps({str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in (state, handler, commands)}, indent=2))


if __name__ == "__main__":
    main()
