"""Test the production audio HAL against a register model, without hardware.

Both default TX and optional RX speech paths run. This verifies register choices,
ADC preservation and ownership, not analogue audibility or target timing.
Pass --source and --regs from an exact prepared tree, or select overlay audio.rs
with the pinned upstream regs.rs. A rustup-provided rustc must be on PATH.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
MODEL = r'''
#![allow(dead_code)]
extern crate self as critical_section;
extern crate self as embassy_sync;
extern crate self as ferrite_core;
pub fn with<R>(f: impl FnOnce(&()) -> R) -> R { f(&()) }
pub mod blocking_mutex { pub mod raw { pub struct CriticalSectionRawMutex; } }
pub mod signal {
    use std::{marker::PhantomData,sync::atomic::{AtomicU8,Ordering::Relaxed}};
    pub struct Signal<M,T> { value:AtomicU8, marker:PhantomData<(M,T)> }
    impl<M> Signal<M,u8> {
        pub const fn new()->Self{Self{value:AtomicU8::new(255),marker:PhantomData}}
        pub fn signal(&self,value:u8){self.value.store(value,Relaxed)}
        pub fn signaled(&self)->bool{self.value.load(Relaxed)!=255}
        pub fn reset(&self){self.value.store(255,Relaxed)}
        pub fn try_take(&self)->Option<u8>{match self.value.swap(255,Relaxed){255=>None,x=>Some(x)}}
    }
}
pub mod audio {pub const ADC_HZ:u32=48000;pub const DAC_HZ:u32=48000;pub const BLOCK_IN:usize=384;pub const BLOCK_DAC:usize=128;}
pub mod clocktree {#[derive(Clone,Copy)]pub struct Tree(pub u32);impl Tree{pub fn reload(self,hz:u32)->u32{self.0/hz}}}
pub mod screenpwm {pub fn dma2_users(old:u8,user:u8,on:bool)->u8{if on{old|user}else{old & !user}}}
#[cfg(all(feature="c4fm-speech",feature="rx-audio-probe"))]
pub mod c4voice {#[path=__PROBE_PATH__]pub mod probe;}
pub mod board {pub static AMP_EN:[crate::hal::gpio::Pin;2]=[crate::hal::gpio::pin(0x2000,8),crate::hal::gpio::pin(0x5000,4)];}
pub mod hal {
    use std::{collections::BTreeMap,sync::{Mutex,OnceLock}};
    #[derive(Default)]pub struct Bank{pub regs:BTreeMap<u32,u32>,pub writes:Vec<(u32,u32)>}
    pub fn bank()->&'static Mutex<Bank>{static BANK:OnceLock<Mutex<Bank>>=OnceLock::new();BANK.get_or_init(||Mutex::new(Bank::default()))}
    pub fn rd(at:u32)->u32{*bank().lock().unwrap().regs.get(&at).unwrap_or(&0)}
    pub fn wr(at:u32,value:u32){let mut b=bank().lock().unwrap();b.regs.insert(at,value);b.writes.push((at,value));if at==0x40020404{let old=*b.regs.get(&0x40020400).unwrap_or(&0);b.regs.insert(0x40020400,old & !value);}}
    pub fn modify(at:u32,clear:u32,set:u32){wr(at,(rd(at)& !clear)|set)}
    pub mod gpio {
        pub const GPIOA:u32=0x1000;pub const GPIOC:u32=0x3000;
        #[derive(Clone,Copy)]pub struct Pin(u32);
        pub enum Mode{Analog,OutPp}
        pub const fn pin(bank:u32,n:u32)->Pin{Pin(bank+n)}
        impl Pin{pub fn config(self,_:Mode){}pub fn write(self,v:bool){super::wr(self.0,u32::from(v))}pub fn output(self,v:bool,m:Mode){self.config(m);self.write(v)}pub fn out_level(self)->bool{super::rd(self.0)!=0}}
    }
    pub mod clock {pub fn tree()->crate::clocktree::Tree{crate::clocktree::Tree(120_000_000)}pub fn sysclk_hz()->u32{120_000_000}}
    pub mod irq {pub fn enable(n:u16,_:u8){super::wr(0xffff0000+u32::from(n)*4,1)}pub fn disable(n:u16){super::wr(0xffff0000+u32::from(n)*4,0)}}
    pub mod time{pub fn cycles()->u32{0}}
    pub mod uart {pub fn poll_rx(){}}
    pub mod tone {use std::sync::atomic::{AtomicBool,Ordering::Relaxed};static ON:AtomicBool=AtomicBool::new(false);pub fn playing()->bool{ON.load(Relaxed)}pub fn set(value:bool){ON.store(value,Relaxed)}}
    #[path=__REGS_PATH__]
    pub mod regs;
    #[path=__AUDIO_PATH__]
    pub mod audio;
    pub fn retime(hz:u32){audio::retime(crate::clocktree::Tree(hz))}
    pub fn adc_snapshot()->Vec<(u32,u32)>{bank().lock().unwrap().regs.iter().filter(|(at,_)|(**at>=0x40020000&&**at<0x40020100)||(**at>=regs::ADC1&&**at<regs::ADC1+0x100)||(**at>=regs::TMR4&&**at<regs::TMR4+0x100)||**at==0xffff002c).map(|(&a,&v)|(a,v)).collect()}
}

#[cfg(all(test,feature="c4fm-speech"))]
#[test]
fn receive_speaker_handoffs_preserve_capture_and_tx() {
    use hal::{audio as a,regs::*,rd,wr,modify};
    use std::sync::atomic::Ordering::Relaxed;
    a::capture_start();
    let captured=hal::adc_snapshot();
    let ch2=0x11110000 & DAC_CTRL_CH2_MASK;
    wr(DAC_CTRL,ch2);
    assert!(a::rx_play_start());assert!(a::rx_playing());
    assert_eq!(rd(0x300c),0);assert_eq!(rd(TMR6+TMR_PR),14999);
    assert_eq!(rd(DAC_CTRL),ch2|DAC_CTRL_EN1|DAC_CTRL_TEN1|DAC_CTRL_TSEL1_TMR6|(1<<12), "RX must enable the output buffer and preserve DAC2");
    assert_eq!(hal::adc_snapshot(),captured);assert!(a::CAPTURING.load(Relaxed));
    assert!(a::rx_play_start()); // Idempotent, no capture reset.
    hal::retime(60_000_000);assert_eq!(rd(TMR6+TMR_PR),7499);
    let captured=hal::adc_snapshot();
    a::play_start();assert!(!a::rx_playing());assert_eq!(rd(0x300c),1);
    assert_eq!(rd(TMR6+TMR_PR),2499);assert_eq!(hal::adc_snapshot(),captured);
    assert_eq!(rd(DAC_CTRL),ch2|DAC_CTRL_EN1|DAC_CTRL_TEN1|DAC_CTRL_TSEL1_TMR6|(1<<1)|(1<<12), "TX keeps its original unbuffered setting");
    assert!(!a::rx_play_start());a::rx_play_stop();assert_eq!(rd(0x300c),1);
    assert_eq!(rd(TMR6+TMR_CTRL1)&1,1);
    a::play_stop();assert_eq!(rd(0x300c),0);assert_eq!(hal::adc_snapshot(),captured);
    assert!(a::rx_play_start());
    hal::tone::set(true);wr(TMR6+TMR_PR,333);wr(DAC_CTRL,DAC_CTRL_EN1|DAC_CTRL_TEN1);
    assert!(!a::rx_playing());assert!(!a::rx_play_start());
    a::rx_play_stop();assert_eq!(rd(TMR6+TMR_PR),333);assert_eq!(rd(TMR6+TMR_CTRL1)&1,1);
    assert_eq!(rd(DAC_CTRL),DAC_CTRL_EN1|DAC_CTRL_TEN1);assert_eq!(hal::adc_snapshot(),captured);
    hal::tone::set(false);wr(TMR6+TMR_CTRL1,0);wr(DAC_CTRL,0);modify(CRM_APB1RST,0,CRM_APB1_DAC);
    assert!(a::rx_play_start());assert!(a::rx_playing());
    a::DAC_LATE.store(0,Relaxed);a::DAC_HALF.reset();
    wr(0x40020400,1<<10);a::dac_isr();assert_eq!(a::DAC_LATE.load(Relaxed),0);
    wr(0x40020400,1<<9);a::dac_isr();assert_eq!(a::DAC_LATE.load(Relaxed),1);
    assert_eq!(a::DAC_HALF.try_take(),Some(1));
    wr(0x40020434,160); // DMA2 ch3 count: reading first half, second is free.
    wr(0x40020400,(1<<10)|(1<<9));a::dac_isr();assert_eq!(a::DAC_LATE.load(Relaxed),2);
    assert_eq!(a::DAC_HALF.try_take(),Some(1));
    wr(0x40020434,80); // Reading second half, first is free.
    wr(0x40020400,(1<<10)|(1<<9));a::dac_isr();assert_eq!(a::DAC_HALF.try_take(),Some(0));
    wr(0x40020400,0);a::dac_isr();assert_eq!(a::DAC_HALF.try_take(),None);
    a::rx_play_stop();assert!(!a::rx_playing());assert_eq!(rd(0x300c),0);
    assert_eq!(hal::adc_snapshot(),captured);assert!(a::CAPTURING.load(Relaxed));
}

#[cfg(all(test,not(feature="c4fm-speech")))]
#[test]
fn default_playback_keeps_original_tx_rate_and_route(){
    use hal::{audio as a,regs::*,rd};
    a::capture_start();let captured=hal::adc_snapshot();a::play_start();
    assert_eq!(rd(0x300c),1);assert_eq!(rd(TMR6+TMR_PR),2499);
    assert_eq!(rd(DAC_CTRL),DAC_CTRL_EN1|DAC_CTRL_TEN1|DAC_CTRL_TSEL1_TMR6|(1<<1)|(1<<12));
    a::play_stop();assert_eq!(rd(0x300c),0);assert_eq!(hal::adc_snapshot(),captured);
}

#[cfg(all(test,feature="c4fm-speech",feature="rx-audio-probe"))]
#[test]
fn output_measurements_follow_hardware_flags_and_freeze_after_stop(){
    use hal::{audio as a,regs::*,rd,wr};
    use c4voice::probe::{RT950_C4FM_PROBE as p,output::RT950_C4FM_OUTPUT as o};
    a::play_stop();hal::tone::set(false);wr(DAC_CTRL,0);
    p.start();assert!(o.frozen_word(0).is_none());
    assert!(a::rx_play_start());assert!(a::rx_play_start()); // second is idempotent
    for pin in board::AMP_EN{pin.write(false);}
    let writes=hal::bank().lock().unwrap().writes.len();a::rx_output_observe();
    assert_eq!(hal::bank().lock().unwrap().writes.len(),writes,"observation must not write hardware");
    for pin in board::AMP_EN{pin.write(true);}a::rx_output_observe();
    // Deliberately perturb the fake pin: measurement must report it, not infer safe intent.
    a::MIC_INJECT.write(true);a::rx_output_observe();a::MIC_INJECT.write(false);
    wr(0x40020400,0);a::dac_isr();
    wr(0x40020400,1<<10);a::dac_isr();
    wr(0x40020434,160);wr(0x40020400,(1<<10)|(1<<9));a::dac_isr();
    a::play_start(); // TX must not contribute RX DMA flags
    wr(0x40020400,1<<10);a::dac_isr();assert!(!a::rx_play_start());
    a::play_stop();hal::tone::set(true);assert!(!a::rx_play_start());hal::tone::set(false);
    wr(DAC_CTRL,DAC_CTRL_EN1);assert!(!a::rx_play_start());wr(DAC_CTRL,0);
    o.pcm(&[-1234;160]);
    p.discard(128,2); // frozen only after the old DMA/IRQ has stopped
    let words:Vec<_>=(0..10).map(|i|o.frozen_word(i).unwrap()).collect();
    assert_eq!(words,[0x43564f31,0x00280001,1234,1,3,3,0xff,0xf8,0xff,3]);
    assert!(o.frozen_word(10).is_none());
    assert!(a::rx_play_start());wr(0x40020400,1<<10);a::dac_isr();a::rx_output_observe();o.pcm(&[-32768;160]);
    assert_eq!((0..10).map(|i|o.frozen_word(i).unwrap()).collect::<Vec<_>>(),words,"frozen counters changed");
    // Exact firmware ordering: stop clears pending hardware flags, then reset/start.
    wr(0x40020400,1<<9);a::rx_play_stop();assert_eq!(rd(0x40020400),0);
    p.start();a::dac_isr();p.discard(128,2);
    assert_eq!((2..10).map(|i|o.frozen_word(i).unwrap()).collect::<Vec<_>>(),[0;8]);
}

'''


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, default=ROOT / 'overlay/firmware/src/hal/audio.rs')
    parser.add_argument('--regs', type=Path, required=True)
    parser.add_argument('--probe', type=Path, default=ROOT / 'overlay/crates/ferrite-core/src/c4voice/probe.rs')
    parser.add_argument('--rustc', default='rustc')
    parser.add_argument('--toolchain', default='nightly-2026-10-01')
    args = parser.parse_args()
    source, regs, probe = args.source.resolve(strict=True), args.regs.resolve(strict=True), args.probe.resolve(strict=True)
    model = MODEL.replace('__AUDIO_PATH__', json.dumps(source.as_posix())).replace('__REGS_PATH__', json.dumps(regs.as_posix())).replace('__PROBE_PATH__', json.dumps(probe.as_posix()))
    with tempfile.TemporaryDirectory(prefix='rt950-rx-audio-') as directory:
        directory = Path(directory)
        generated = directory / 'audio_model.rs'
        generated.write_text(model, encoding='utf-8')
        for speech, diagnostics in ((False,False),(False,True),(True,False),(True,True)):
            executable = directory / ('audio_%d_%d' % (speech, diagnostics))
            if os.name == 'nt':
                executable = executable.with_suffix('.exe')
            command = [args.rustc, '+' + args.toolchain, '--edition=2024', '--test', str(generated), '-o', str(executable)]
            if speech:
                command += ['--cfg', 'feature="c4fm-speech"']
            if diagnostics:
                command += ['--cfg', 'feature="rx-audio-probe"']
            subprocess.run(command, check=True)
            subprocess.run([str(executable), '--test-threads=1'], check=True)
    print(json.dumps(dict(complete=True, configurations=4, source=str(source), regs=str(regs), probe=str(probe),
        source_sha256=hashlib.sha256(source.read_bytes()).hexdigest(),
        regs_sha256=hashlib.sha256(regs.read_bytes()).hexdigest(),
        probe_sha256=hashlib.sha256(probe.read_bytes()).hexdigest(),
        output_sha256=hashlib.sha256(probe.with_name('output.rs').read_bytes()).hexdigest(),
        scope='Actual audio HAL with simulated registers, pins, clocks and IRQs; no analogue or timing proof'), sort_keys=True))


if __name__ == '__main__':
    main()
