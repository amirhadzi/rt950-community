"""Compile and run the synthetic native-speech scheduler model, without hardware.

The actual speech module and DMA-position guard are compiled against small fake
clock, DMA, Voice and UART interfaces. Run with a rustup-provided rustc on PATH;
--source may select the exact prepared firmware file instead of the overlay.
No received traffic, codec fixture or station settings are needed.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TOOLCHAIN = "nightly-2026-10-01"

MODEL = r'''
#![allow(dead_code)]
extern crate self as critical_section;
extern crate self as ferrite_core;
pub static MASKED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub static BEFORE_MASK_US:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
pub static AFTER_MASK:std::sync::atomic::AtomicU32=std::sync::atomic::AtomicU32::new(0);
pub fn with<R>(f: impl FnOnce(&()) -> R) -> R {
    use std::sync::atomic::Ordering::Relaxed;
    if !MASKED.load(Relaxed){crate::hal::time::add_us(BEFORE_MASK_US.swap(0,Relaxed));}
    let old=MASKED.swap(true,Relaxed);let result=f(&());MASKED.store(old,Relaxed);
    if !old {crate::hal::audio::dispatch();match AFTER_MASK.swap(0,Relaxed){
        1=>{crate::board::PTT_DOWN.store(true,Relaxed);},
        2=>{crate::hal::audio::ADC_LATE.fetch_add(1,Relaxed);},
        3=>{crate::hal::audio::DAC_LATE.fetch_add(1,Relaxed);},
        4=>{crate::tasks::test_revoke();},_=>{}
    }}result
}
// Keep conversion transparent here so DMA assertions detect attenuation or
// lost PCM. The real converter's signed endpoints are tested in ferrite-core.
pub mod audio { pub const BLOCK_DAC:usize=128; pub fn to_dac(x:i16)->u16{x as u16} }
pub mod c4voice {
    pub mod probe {
        use std::sync::atomic::{AtomicU32,Ordering::Relaxed};
        pub struct Probe; pub static RT950_C4FM_PROBE:Probe=Probe;
        pub static WAKES:AtomicU32=AtomicU32::new(0);
        pub static BEGIN_DEFERS:AtomicU32=AtomicU32::new(0);
        pub static PENDING_DEFERS:AtomicU32=AtomicU32::new(0);
        pub static STAGES:AtomicU32=AtomicU32::new(0);
        pub static LAST_STAGE_US:AtomicU32=AtomicU32::new(0);
        pub static WAKE_COST_US:AtomicU32=AtomicU32::new(0);
        pub static STAGE_COST_US:AtomicU32=AtomicU32::new(0);
        impl Probe {
            pub fn wake(&self){WAKES.fetch_add(1,Relaxed);crate::hal::time::add_us(WAKE_COST_US.load(Relaxed));}
            pub fn defer(&self,pending:bool){if pending{&PENDING_DEFERS}else{&BEGIN_DEFERS}.fetch_add(1,Relaxed);}
            pub fn stage(&self,_pending:bool,elapsed_us:u32,_complete:bool){
                STAGES.fetch_add(1,Relaxed);LAST_STAGE_US.store(elapsed_us,Relaxed);
                crate::hal::time::add_us(STAGE_COST_US.load(Relaxed));
            }
        }
    }
    #[derive(Clone, Copy, Default)]
    pub struct Stats { pub rf_units:u32,pub test_units:u32,pub decoded:u32,pub rejected:u32,pub overflow:u32,pub underflow:u32 }
    #[derive(Default)]
    pub struct Voice {pub queued:bool,pub test:bool,pub resets:u32,pub progress:u32,pub stats:Stats,
        pub held:bool,pub prefill:bool,pub samples:u32,pub published:u32,pub calls:u32,pub begins:u32,pub more:bool,
        pub idle_on_empty:bool,pub discontinuity:bool}
    impl Voice {
        pub fn get_mut(&mut self)->&mut Self{self}
        pub fn reset(&mut self){self.queued=false;self.test=false;self.progress=0;self.held=false;
            self.prefill=false;self.samples=0;self.more=false;self.resets+=1;self.discontinuity=true;}
        pub fn ready(&self)->bool{self.queued}
        pub fn in_progress(&self)->bool{self.progress!=0}
        pub fn pcm_available(&self)->usize{self.samples as usize}
        pub fn synthesize_step(&mut self)->bool{
            self.calls+=1;if self.progress==0{self.begins+=1;}
            crate::hal::time::add_cost();self.progress+=1;
            if self.progress<crate::hal::time::STAGES.load(std::sync::atomic::Ordering::Relaxed){return false}
            self.queued=self.more;self.more=false;self.progress=0;self.stats.decoded+=1;self.samples+=160;true
        }
        pub fn publish(&mut self){
            if self.held{crate::hal::time::add_us(crate::hal::time::PUBLISH_US.load(std::sync::atomic::Ordering::Relaxed));
                self.held=false;self.prefill=false;self.samples+=160;self.published+=1;self.stats.decoded+=1;}
        }
        pub fn stats(&self)->Stats{self.stats}
        pub fn test_source(&self)->bool{self.test}
        pub fn sample(&mut self)->Option<i16>{
            if crate::MASKED.load(std::sync::atomic::Ordering::Relaxed) {crate::hal::audio::MASKED_WRITES.fetch_add(1,std::sync::atomic::Ordering::Relaxed);}
            crate::hal::time::add_cycles(crate::hal::time::SAMPLE_CYCLES.load(std::sync::atomic::Ordering::Relaxed));
            if crate::MASKED.load(std::sync::atomic::Ordering::Relaxed) && !crate::hal::audio::rx_refillable(crate::hal::audio::EXPECTED_HALF.load(std::sync::atomic::Ordering::Relaxed) as u8,1) {
                crate::hal::audio::ACTIVE_WRITES.fetch_add(1,std::sync::atomic::Ordering::Relaxed);
            }
            if self.samples==0{None}else{self.samples-=1;Some(800)}
        }
        pub fn underflow(&mut self){self.stats.underflow+=1;self.queued=false;self.progress=0;
            self.held=false;self.prefill=false;self.samples=0;}
        pub fn prefilled(&self)->bool{self.prefill}
        pub fn take_discontinuity(&mut self)->bool{std::mem::take(&mut self.discontinuity)}
        pub fn idle(&self)->bool{self.idle_on_empty && self.samples==0 && !self.held && !self.queued}
    }
}
pub mod decoders { pub enum Decoder { C4fmVoice(crate::c4voice::Voice,u16), Off } }
pub mod board {
    pub static PTT_DOWN:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
    pub struct Key; impl Key {pub fn read(&self)->bool{!PTT_DOWN.load(std::sync::atomic::Ordering::Relaxed)}}
    pub const KEY_PTT:Key=Key;pub const KEY_SIDE1:Key=Key;pub const KEY_SIDE2:Key=Key;
}
pub mod hal {
    pub mod clock {
        use std::sync::atomic::{AtomicU32,Ordering::Relaxed};
        pub static MHZ:AtomicU32=AtomicU32::new(120);
        pub fn mhz()->u32{MHZ.load(Relaxed)}
    }
    pub mod time {
        use std::sync::atomic::{AtomicU32,Ordering::Relaxed};
        pub static CYCLES:AtomicU32=AtomicU32::new(0);
        pub static COST_US:AtomicU32=AtomicU32::new(1000);
        pub static STAGES:AtomicU32=AtomicU32::new(1);
        pub static PUBLISH_US:AtomicU32=AtomicU32::new(0);
        pub static SAMPLE_CYCLES:AtomicU32=AtomicU32::new(0);
        pub fn cycles()->u32{CYCLES.load(Relaxed)}
        pub fn add_cycles(c:u32){let old=CYCLES.fetch_add(c,Relaxed);super::audio::advance(old,old+c);}
        pub fn add_us(us:u32){add_cycles(us*super::clock::mhz());}
        pub fn add_cost(){add_us(COST_US.load(Relaxed));}
    }
    pub mod audio {
        use std::sync::atomic::{AtomicBool,AtomicU16,AtomicU32,Ordering::Relaxed};
        pub static ADC_LATE:AtomicU32=AtomicU32::new(0);pub static DAC_LATE:AtomicU32=AtomicU32::new(0);
        pub static PLAYING:AtomicBool=AtomicBool::new(false);
        pub static NEXT_HALF:AtomicU32=AtomicU32::new(u32::MAX);
        pub static DAC_BUF:[AtomicU16;256]=[const{AtomicU16::new(0)};256];
        pub struct Half;pub static DAC_HALF:Half=Half;
        impl Half{pub fn signaled(&self)->bool{NEXT_HALF.load(Relaxed)<2} pub fn try_take(&self)->Option<u8>{let n=NEXT_HALF.swap(u32::MAX,Relaxed);if n<2{Some(n as u8)}else{None}}}
        pub fn rx_play_stop(){PLAYING.store(false,Relaxed);NEXT_HALF.store(u32::MAX,Relaxed);IRQ_FLAGS.store(0,Relaxed)}
        pub fn rx_playing()->bool{PLAYING.load(Relaxed)}
        pub static MASKED_WRITES:AtomicU32=AtomicU32::new(0);
        pub static POSITION:AtomicU32=AtomicU32::new(128);
        pub static POSITION_AT:AtomicU32=AtomicU32::new(0);
        pub static AUTO_IRQ:AtomicBool=AtomicBool::new(false);
        pub static IRQ_FLAGS:AtomicU32=AtomicU32::new(0);
        pub static EXPECTED_HALF:AtomicU32=AtomicU32::new(0);
        pub static ACTIVE_WRITES:AtomicU32=AtomicU32::new(0);
        pub static UART_POLLS:AtomicU32=AtomicU32::new(0);
        pub static UART_LAST:AtomicU32=AtomicU32::new(0);
        pub static UART_MAX_GAP:AtomicU32=AtomicU32::new(0);
        pub static OBSERVE_US:AtomicU32=AtomicU32::new(0);
        pub fn rx_output_observe(){
            assert!(!crate::MASKED.load(Relaxed),"output observation entered masked refill");
            super::time::add_us(OBSERVE_US.load(Relaxed));
        }
        pub fn rx_refill_poll(){
            assert!(crate::MASKED.load(Relaxed));
            let now=super::time::cycles();let last=UART_LAST.swap(now,Relaxed);
            if UART_POLLS.fetch_add(1,Relaxed)!=0 {UART_MAX_GAP.fetch_max(now.wrapping_sub(last),Relaxed);}
            super::time::add_us(2); // separate bounded UART-service cost in model
        }
        pub fn advance(old:u32,new:u32){
            if !AUTO_IRQ.load(Relaxed)||!rx_playing(){return}
            let at=POSITION_AT.load(Relaxed);let samples=super::clock::mhz().max(1)*125;
            let start=256-POSITION.load(Relaxed).min(256);
            let first=(start+old.wrapping_sub(at)/samples)/128;
            let last=(start+new.wrapping_sub(at)/samples)/128;
            for boundary in first+1..=last {IRQ_FLAGS.fetch_or(1<<((boundary-1)%2),Relaxed);}
            dispatch();
        }
        pub fn dispatch(){
            if crate::MASKED.load(Relaxed){return}
            let flags=IRQ_FLAGS.swap(0,Relaxed);if flags==0{return}
            if flags==3||DAC_HALF.signaled(){DAC_LATE.fetch_add(1,Relaxed);}
            let half=if flags==3{if position()>128{1}else{0}}else{if flags==1{0}else{1}};
            NEXT_HALF.store(half,Relaxed);
        }
        fn position()->u32 {
            let start=POSITION.load(Relaxed);if start==0{return 0}
            let elapsed=super::time::cycles().wrapping_sub(POSITION_AT.load(Relaxed))/super::clock::mhz().max(1)/125;
            (start+256-elapsed%256-1)%256+1
        }
        const DMA2:u32=0;const CH_DTCNT:u32=4;
        fn ch(_base:u32,_channel:u32)->u32{0}
        fn rd(_address:u32)->u32{position()}
__REFILLABLE__
        pub fn rx_play_start()->bool{PLAYING.store(true,Relaxed);true}
    }
}
mod tasks {
    pub fn test_revoke(){speech::revoke();}
    mod hf_digital { pub fn source()->(Option<(u32,u32,bool)>,u32){(Some((0,1,true)),0)} }
    mod speech {
__SPEECH__
    }
    #[test]
    fn clock_refusal_latches_and_preserves_deadline_limits() {
        use std::sync::atomic::Ordering::Relaxed;
        use crate::{c4voice::Voice,decoders::Decoder,hal::{audio,clock,time}};
        let mut slot=Decoder::C4fmVoice(Voice::default(),0);
        fn queue(slot:&mut Decoder,test:bool){if let Decoder::C4fmVoice(v,_)=slot{v.queued=true;v.test=test}}
        fn decoded(slot:&Decoder)->u32{match slot{Decoder::C4fmVoice(v,_)=>v.stats.decoded,_=>0}}
        for speed in [0,24,80,119] {
            speech::configure(1);speech::arm_test(1);queue(&mut slot,true);
            clock::MHZ.store(speed,Relaxed);audio::PLAYING.store(true,Relaxed);
            let before=speech::stats();let old=decoded(&slot);
            speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
            assert_eq!(decoded(&slot),old);assert_eq!(speech::stats()[8],before[8]+1);
            assert_eq!(speech::stats()[7],0);assert_eq!(speech::test_source(),0);
            assert!(!audio::rx_playing());assert!(!speech::speaker());assert_eq!(speech::requested(),0);
            if let Decoder::C4fmVoice(v,_)=&slot{assert!(!v.queued);assert!(!v.test);assert!(v.resets>0)}
            // A clock increase and new queued bits alone must not clear the latch.
            clock::MHZ.store(120,Relaxed);queue(&mut slot,true);
            speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
            assert_eq!(decoded(&slot),old);assert_eq!(speech::stats()[8],before[8]+1);
        }
        // An explicitly configured RF session can retry at the supported speed.
        speech::configure(1);queue(&mut slot,false);time::CYCLES.store(0,Relaxed);
        speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);assert_eq!(decoded(&slot),1);assert_eq!(speech::stats()[7],1000);
        // Four 1.2 ms stages cost 4.8 ms overall, in 3.6 ms and 1.2 ms slices.
        queue(&mut slot,false);time::STAGES.store(4,Relaxed);time::COST_US.store(1200,Relaxed);
        time::CYCLES.store(0,Relaxed);let failures=speech::stats()[8];
        speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);assert_eq!(decoded(&slot),1);
        assert_eq!(speech::stats()[7],3600);assert_eq!(speech::stats()[8],failures);
        // Pending work defers when ADC processing has already used 5.5 ms.
        let pending_defers=crate::c4voice::probe::PENDING_DEFERS.load(Relaxed);
        time::CYCLES.store(5500*120,Relaxed);speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(decoded(&slot),1);assert_eq!(time::cycles(),5500*120);
        assert_eq!(crate::c4voice::probe::PENDING_DEFERS.load(Relaxed),pending_defers+1);
        time::CYCLES.store(0,Relaxed);speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(decoded(&slot),2);assert_eq!(speech::stats()[8],failures);
        // A completed frame ends the wake even with remaining slice budget.
        time::STAGES.store(1,Relaxed);
        // Cheap staged preparation uses the same 1 ms reserve as pending work.
        queue(&mut slot,false);time::COST_US.store(1000,Relaxed);
        let begin_defers=crate::c4voice::probe::BEGIN_DEFERS.load(Relaxed);
        time::CYCLES.store(5500*120,Relaxed);speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(decoded(&slot),2);assert_eq!(time::cycles(),5500*120);
        assert_eq!(crate::c4voice::probe::BEGIN_DEFERS.load(Relaxed),begin_defers+1);
        assert_eq!(speech::stats()[8],failures);
        time::CYCLES.store(5499*120,Relaxed);speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(decoded(&slot),3);
        // Harmonic work already pending uses the same reserve.
        queue(&mut slot,false);if let Decoder::C4fmVoice(v,_)=&mut slot{v.progress=1;}
        time::CYCLES.store(5000*120,Relaxed);speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(decoded(&slot),4);assert_eq!(time::cycles(),6000*120);
        // The original per-slice and entire-half limits must remain intact.
        queue(&mut slot,false);time::COST_US.store(4001,Relaxed);time::CYCLES.store(0,Relaxed);
        let failures=speech::stats()[8];speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(speech::stats()[8],failures+1);assert_eq!(speech::stats()[7],4001);
        speech::arm_test(1);queue(&mut slot,true);time::COST_US.store(1500,Relaxed);
        if let Decoder::C4fmVoice(v,_)=&mut slot{v.progress=1;}
        time::CYCLES.store(5001*120,Relaxed);speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(speech::stats()[8],failures+2);assert_eq!(speech::test_source(),0);

        // A retained complete frame must not enter C publication at an unsupported clock.
        // This directly tests the local contract even though the normal audio governor
        // prevents a live capture from switching from120MHz to24MHz.
        for speed in [0,24,80,119] {
            speech::configure(1);speech::arm_test(1);clock::MHZ.store(speed,Relaxed);
            time::CYCLES.store(0,Relaxed);time::PUBLISH_US.store(200,Relaxed);
            slot=Decoder::C4fmVoice(Voice{held:true,prefill:true,samples:320,test:true,..Voice::default()},0);
            let mut playback=speech::Playback::new();let before=speech::stats();
            let service=speech::service_dac(&mut playback,&mut slot,1);
            speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,service,true);
            assert_eq!(speech::stats()[8],before[8]+1,"one low-clock refusal only");
            assert_eq!(speech::stats()[7],before[7]);assert_eq!(time::cycles(),0);
            assert!(!audio::rx_playing());assert_eq!(speech::test_source(),0);
            if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.published,0);assert!(!v.held);assert!(!v.test)}
            clock::MHZ.store(120,Relaxed);
            if let Decoder::C4fmVoice(v,_)=&mut slot{v.held=true;v.prefill=true;v.samples=320;}
            speech::service_dac(&mut playback,&mut slot,1);
            if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.published,0,"raising the clock must not clear the fault")}
        }

        // Actual service_dac includes one conversion plus both256sample startup fills.
        // No queued unit remains, so synthesize must still account this publication-only wake.
        speech::configure(1);clock::MHZ.store(120,Relaxed);time::CYCLES.store(0,Relaxed);
        time::PUBLISH_US.store(200,Relaxed);time::SAMPLE_CYCLES.store(120,Relaxed);
        slot=Decoder::C4fmVoice(Voice{held:true,prefill:true,samples:320,..Voice::default()},0);
        let mut playback=speech::Playback::new();
        assert_eq!(speech::service_dac(&mut playback,&mut slot,1),0);
        speech::permit(1);
        let service=speech::service_dac(&mut playback,&mut slot,1);
        assert_eq!(service,456*120);assert!(audio::rx_playing());
        let before=speech::stats()[8];speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,service,true);
        assert_eq!(speech::stats()[8],before);assert!(speech::stats()[7]>=456);
        if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.published,1);assert_eq!(v.samples,224);assert_eq!(v.calls,0)}

        // Neither hard guard is conditional on another unit being ready.
        for (prefix_us,publish_us) in [(0,4001),(6301,200)] {
            speech::configure(1);time::CYCLES.store(prefix_us*120,Relaxed);
            time::PUBLISH_US.store(publish_us,Relaxed);time::SAMPLE_CYCLES.store(0,Relaxed);
            slot=Decoder::C4fmVoice(Voice{held:true,prefill:true,samples:320,..Voice::default()},0);
            let mut playback=speech::Playback::new();speech::service_dac(&mut playback,&mut slot,1);
            speech::permit(1);let service=speech::service_dac(&mut playback,&mut slot,1);
            let before=speech::stats()[8];speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,service,true);
            assert_eq!(speech::stats()[8],before+1);assert!(!audio::rx_playing());
            if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.published,1);assert_eq!(v.calls,0)}
        }

        // A1ms service prefix leaves only two1ms harmonic stages before the3ms
        // admission boundary. It cannot be forgotten at the start of the loop.
        speech::configure(1);time::CYCLES.store(1000*120,Relaxed);
        time::STAGES.store(9,Relaxed);time::COST_US.store(1000,Relaxed);
        slot=Decoder::C4fmVoice(Voice{queued:true,progress:1,..Voice::default()},0);
        let before=speech::stats()[8];speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,1000*120,true);
        assert_eq!(speech::stats()[8],before);assert_eq!(time::cycles(),3000*120);
        if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.calls,2);assert_eq!(v.progress,3);assert!(v.queued)}

        // A new begin does not get another fresh4ms after1.5ms of DAC service.
        speech::configure(1);time::CYCLES.store(1500*120,Relaxed);
        time::STAGES.store(1,Relaxed);time::COST_US.store(2501,Relaxed);
        slot=Decoder::C4fmVoice(Voice{queued:true,..Voice::default()},0);
        let before=speech::stats()[8];speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,1500*120,true);
        assert_eq!(speech::stats()[8],before+1);assert_eq!(time::cycles(),4001*120);
        if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.begins,1);assert_eq!(v.calls,1)}

        // Completing one unit ends this wake even when another packed unit waits.
        speech::configure(1);time::CYCLES.store(1000*120,Relaxed);time::COST_US.store(1000,Relaxed);
        slot=Decoder::C4fmVoice(Voice{queued:true,more:true,..Voice::default()},0);
        let before=speech::stats()[8];speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,1000*120,true);
        assert_eq!(speech::stats()[8],before);assert_eq!(time::cycles(),2000*120);
        if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.begins,1);assert_eq!(v.stats.decoded,1);assert!(v.queued)}

        // Instrumentation contributes to the existing measured budgets. It must
        // neither create a fresh allowance nor hide its own work after a stage.
        use crate::c4voice::probe;
        speech::configure(1);time::CYCLES.store(0,Relaxed);
        probe::WAKE_COST_US.store(10,Relaxed);
        audio::OBSERVE_US.store(3,Relaxed);
        slot=Decoder::C4fmVoice(Voice::default(),0);
        let mut playback=speech::Playback::new();let wakes=probe::WAKES.load(Relaxed);
        let service=speech::service_dac(&mut playback,&mut slot,1);
        assert_eq!(probe::WAKES.load(Relaxed),wakes+1);assert_eq!(service,13*120);
        speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,service,true);
        probe::WAKE_COST_US.store(0,Relaxed);
        audio::OBSERVE_US.store(0,Relaxed);
        speech::configure(1);time::CYCLES.store(0,Relaxed);
        time::COST_US.store(3990,Relaxed);probe::STAGE_COST_US.store(20,Relaxed);
        slot=Decoder::C4fmVoice(Voice{queued:true,..Voice::default()},0);
        let failures=speech::stats()[8];let stages=probe::STAGES.load(Relaxed);
        speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(probe::STAGES.load(Relaxed),stages+1);
        assert_eq!(probe::LAST_STAGE_US.load(Relaxed),3990);
        assert_eq!(speech::stats()[7],4010);assert_eq!(speech::stats()[8],failures+1);
        assert!(!audio::rx_playing());
        // Low clock still refuses before either codec or stage instrumentation.
        speech::configure(1);clock::MHZ.store(24,Relaxed);time::CYCLES.store(0,Relaxed);
        slot=Decoder::C4fmVoice(Voice{queued:true,..Voice::default()},0);
        let stages=probe::STAGES.load(Relaxed);speech::synthesize(&mut speech::Playback::new(),&mut slot,1,0,0,true);
        assert_eq!(probe::STAGES.load(Relaxed),stages);assert_eq!(time::cycles(),0);
        clock::MHZ.store(120,Relaxed);probe::STAGE_COST_US.store(0,Relaxed);

        // Actual startup fills/drain: all valid samples reach their proper DMA
        // half, bothhalves are initialized, and even a grant afterRFidle does
        // not truncate the alreadycopied tail.64is a defensive partialfirst
        // case; production startup admits complete160sampleframes only.
        for samples in [64u32,160,256,320] { for idle_on_empty in [false,true] {
            speech::configure(1);time::CYCLES.store(0,Relaxed);
            time::PUBLISH_US.store(0,Relaxed);time::SAMPLE_CYCLES.store(0,Relaxed);
            audio::NEXT_HALF.store(u32::MAX,Relaxed);
            for value in &audio::DAC_BUF{value.store(0xaaaa,Relaxed)}
            slot=Decoder::C4fmVoice(Voice{prefill:true,samples,idle_on_empty,..Voice::default()},0);
            let mut playback=speech::Playback::new();
            speech::service_dac(&mut playback,&mut slot,1);
            assert!(!audio::rx_playing());
            speech::permit(1);speech::service_dac(&mut playback,&mut slot,1);
            assert!(audio::rx_playing(),"lateidlegrant must preserveDMA tail");
            for (i,value) in audio::DAC_BUF.iter().enumerate(){
                assert_eq!(value.load(Relaxed),if (i as u32)<samples{800}else{0},"startup{samples}/{i}");
            }
            let mut emitted=Vec::new();let mut halves=0;
            while audio::rx_playing() && halves<4 {
                let half=halves%2;
                emitted.extend(audio::DAC_BUF[half*128..(half+1)*128].iter().map(|v|v.load(Relaxed)));
                audio::NEXT_HALF.store(half as u32,Relaxed);
                speech::service_dac(&mut playback,&mut slot,1);halves+=1;
            }
            assert!(!audio::rx_playing());assert_eq!(halves,if samples>=256{3}else{2});
            assert_eq!(emitted.iter().filter(|v|**v==800).count(),samples as usize);
            assert!(emitted[..samples as usize].iter().all(|v|*v==800));
            assert!(emitted[samples as usize..].iter().all(|v|*v==0));
            if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.stats.underflow,1);}
        } }
        // A revoked/PTT session cannot inherit its pending startup request.
        speech::configure(1);slot=Decoder::C4fmVoice(Voice{prefill:true,samples:320,..Voice::default()},0);
        let mut playback=speech::Playback::new();playback.synced();
        speech::service_dac(&mut playback,&mut slot,1);assert_eq!(speech::requested(),1);
        crate::board::PTT_DOWN.store(true,Relaxed);
        speech::service_dac(&mut playback,&mut slot,1);playback.sync(&mut slot);
        assert_eq!(speech::requested(),0);assert!(!audio::rx_playing());
        if let Decoder::C4fmVoice(v,_)=&slot{assert_eq!(v.samples,0);assert!(!v.prefill);}
        crate::board::PTT_DOWN.store(false,Relaxed);
    }
    #[test]
    fn deferred_deadlines_and_pcm_ownership() {
        use std::sync::atomic::Ordering::Relaxed;
        use crate::{decoders::Decoder,hal::{audio,time}};
        fn setup(samples:u32,half:u32,remaining:u32)->(speech::Playback,Decoder) {
            use std::sync::atomic::Ordering::Relaxed;
            use crate::{c4voice::Voice,decoders::Decoder,hal::{audio,clock,time}};
            speech::configure(1);clock::MHZ.store(120,Relaxed);time::CYCLES.store(0,Relaxed);
            time::PUBLISH_US.store(0,Relaxed);time::SAMPLE_CYCLES.store(120,Relaxed);
            time::COST_US.store(750,Relaxed);time::STAGES.store(2,Relaxed);
            audio::NEXT_HALF.store(u32::MAX,Relaxed);audio::POSITION.store(remaining,Relaxed);
            audio::POSITION_AT.store(0,Relaxed);audio::MASKED_WRITES.store(0,Relaxed);
            audio::ACTIVE_WRITES.store(0,Relaxed);audio::EXPECTED_HALF.store(half,Relaxed);
            audio::UART_POLLS.store(0,Relaxed);audio::UART_MAX_GAP.store(0,Relaxed);
            audio::AUTO_IRQ.store(false,Relaxed);
            let mut p=speech::Playback::new();p.synced();
            let mut s=Decoder::C4fmVoice(Voice{prefill:true,samples:320,..Voice::default()},0);
            speech::service_dac(&mut p,&mut s,1);speech::permit(1);
            s=Decoder::C4fmVoice(Voice{queued:true,progress:1,samples,more:true,..Voice::default()},0);
            audio::PLAYING.store(true,Relaxed);audio::NEXT_HALF.store(half,Relaxed);
            audio::AUTO_IRQ.store(true,Relaxed);
            for sample in &audio::DAC_BUF{sample.store(0xaaaa,Relaxed)}
            (p,s)
        }
        // Model both DMA halves and all event ages within one8msADC period.
        // The ADC work costs800us; one or three last harmonic stages cost750us
        // each; the actual integer copy is charged128us, inside its1msreserve.
        for half in 0..2 {for age_ms in 0..=8 {for samples in [0,32,64,96,127] {for left in [1,3] {
            let remaining=128-age_ms*8+half*128;
            let (mut p,mut s)=setup(samples,half,remaining);
            time::STAGES.store(1+left,Relaxed);
            let failures=speech::stats()[8];let late=audio::DAC_LATE.load(Relaxed);
            let pre=speech::service_dac(&mut p,&mut s,1);
            assert!(audio::DAC_HALF.signaled(),"defer must not consume the event");
            if let Decoder::C4fmVoice(v,_)=&s {assert_eq!(v.stats.underflow,0);assert_eq!(v.samples,samples);}
            time::add_us(800);
            speech::synthesize(&mut p,&mut s,1,0,pre,true);
            assert!(audio::rx_playing());assert!(!audio::DAC_HALF.signaled());
            assert_eq!(audio::MASKED_WRITES.load(Relaxed),128);
            assert_eq!(audio::ACTIVE_WRITES.load(Relaxed),0);
            assert_eq!(audio::UART_POLLS.load(Relaxed),16);
            assert!(audio::UART_MAX_GAP.load(Relaxed)<=10*120);
            assert_eq!(speech::stats()[8],failures);assert_eq!(audio::DAC_LATE.load(Relaxed),late);
            if let Decoder::C4fmVoice(v,_)=&s {
                assert_eq!(v.stats.underflow,0);assert_eq!(v.stats.decoded,1);
                assert_eq!(v.samples,samples+32);assert!(v.queued);assert_eq!(v.calls,left);
            }
            for (i,value) in audio::DAC_BUF.iter().enumerate(){
                assert_eq!(value.load(Relaxed),if i/128==half as usize{800}else{0xaaaa});
            }
        }}}}
        // Insufficient final-stage budget remains a real underflow, never
        // delayed into another wake or concealed by inventing decoded output.
        let (mut p,mut s)=setup(32,0,128);time::STAGES.store(8,Relaxed);
        let pre=speech::service_dac(&mut p,&mut s,1);time::add_us(800);
        speech::synthesize(&mut p,&mut s,1,0,pre,true);
        if let Decoder::C4fmVoice(v,_)=&s{assert_eq!(v.stats.underflow,1);assert_eq!(v.stats.decoded,0);assert!(!v.queued);}
        assert!(!audio::DAC_HALF.signaled());
        // Stale/active/near-deadline halves are never touched, even though the
        // codec can complete. Both inactive-half index conventions are checked.
        for (half,remaining) in [(0,240),(1,110),(0,18),(1,146),(0,0),(1,0)] {
            let (mut p,mut s)=setup(64,half,remaining);
            let pre=speech::service_dac(&mut p,&mut s,1);time::add_us(800);
            let late=audio::DAC_LATE.load(Relaxed);
            speech::synthesize(&mut p,&mut s,1,0,pre,true);
            assert!(!audio::rx_playing());assert_eq!(audio::DAC_LATE.load(Relaxed),late+1);
            assert_eq!(audio::MASKED_WRITES.load(Relaxed),0);
            assert!(audio::DAC_BUF.iter().all(|x|x.load(Relaxed)==0xaaaa));
        }
        // Crossing another edge while the original event is unread must set
        // DAC_LATE, even if the physical position becomes writable again.
        let (mut p,mut s)=setup(64,0,129);
        let pre=speech::service_dac(&mut p,&mut s,1);time::add_us(800);
        speech::synthesize(&mut p,&mut s,1,0,pre,true);
        assert!(!audio::rx_playing());assert_eq!(audio::MASKED_WRITES.load(Relaxed),0);
        // Time can pass between the outer check and entering the mask. The
        // repeated hardware-position check must reject rather than copy late.
        let (mut p,mut s)=setup(64,0,24);
        let pre=speech::service_dac(&mut p,&mut s,1);crate::BEFORE_MASK_US.store(500,Relaxed);
        speech::synthesize(&mut p,&mut s,1,0,pre,true);
        assert!(!audio::rx_playing());assert_eq!(audio::MASKED_WRITES.load(Relaxed),0);
        // Every post-copy cancellation/loss remains visible and stops the DAC.
        for action in 1..=4 {
            let (mut p,mut s)=setup(64,0,128);
            let pre=speech::service_dac(&mut p,&mut s,1);crate::AFTER_MASK.store(action,Relaxed);
            speech::synthesize(&mut p,&mut s,1,0,pre,true);
            assert_eq!(audio::MASKED_WRITES.load(Relaxed),128);assert!(!audio::rx_playing());
            assert_eq!(audio::ACTIVE_WRITES.load(Relaxed),0);crate::board::PTT_DOWN.store(false,Relaxed);
        }
        // New DMA/ADC loss evidence cancels instead of writing a signaled half.
        for adc in [false,true] {
            let (mut p,mut s)=setup(64,0,128);
            let pre=speech::service_dac(&mut p,&mut s,1);
            if adc {audio::ADC_LATE.fetch_add(1,Relaxed);}else{audio::DAC_LATE.fetch_add(1,Relaxed);}
            speech::synthesize(&mut p,&mut s,1,0,pre,true);
            assert!(!audio::rx_playing());assert_eq!(audio::MASKED_WRITES.load(Relaxed),0);
        }
        // PTT cancellation, a feed-time replacement/lease reset, and skipped
        // ADC input cannot run a new BEGIN under the deferred admission policy.
        for cancellation in 0..6 {
            let (mut p,mut s)=setup(64,0,128);
            let pre=speech::service_dac(&mut p,&mut s,1);
            if cancellation==0 {crate::board::PTT_DOWN.store(true,Relaxed);}
            if cancellation==1 {if let Decoder::C4fmVoice(v,_)=&mut s{v.progress=0;}}
            if cancellation==2 {if let Decoder::C4fmVoice(v,_)=&mut s{v.reset();}}
            if cancellation==5 {if let Decoder::C4fmVoice(v,_)=&mut s{v.discontinuity=true;}}
            let failures=speech::stats()[8];
            if cancellation==4 {if let Decoder::C4fmVoice(v,_)=&mut s{v.progress=0;}time::add_us(6501);}
            speech::synthesize(&mut p,&mut s,1,0,pre,cancellation!=3);
            if let Decoder::C4fmVoice(v,_)=&s{assert_eq!(v.begins,0);assert_eq!(v.calls,0);}
            assert!(!audio::DAC_HALF.signaled());
            if cancellation==4{assert_eq!(speech::stats()[8],failures+1);}
            crate::board::PTT_DOWN.store(false,Relaxed);
        }
        // Refill work participates in both hard totals and its own1ms reserve.
        let (mut p,mut s)=setup(64,0,128);
        let pre=speech::service_dac(&mut p,&mut s,1);time::SAMPLE_CYCLES.store(1200,Relaxed);
        let failures=speech::stats()[8];speech::synthesize(&mut p,&mut s,1,0,pre,true);
        assert!(!audio::rx_playing());assert_eq!(speech::stats()[8],failures+1);
        // Delayed DSP cannot consume a fresh synthesis allowance after6.5ms.
        let (mut p,mut s)=setup(64,0,128);
        let pre=speech::service_dac(&mut p,&mut s,1);time::add_us(6501);
        let failures=speech::stats()[8];speech::synthesize(&mut p,&mut s,1,0,pre,true);
        assert!(!audio::rx_playing());assert_eq!(speech::stats()[8],failures+1);
        assert_eq!(audio::MASKED_WRITES.load(Relaxed),0);
    }
    #[test]
    fn staged_preparation_progresses_after_busy_receive_without_relaxing_limits() {
        use std::sync::atomic::Ordering::Relaxed;
        use crate::{decoders::Decoder,hal::time};
        fn setup() -> (speech::Playback,Decoder) {
            use std::sync::atomic::Ordering::Relaxed;
            use crate::{c4voice::{Voice,probe},decoders::Decoder,hal::{audio,clock,time}};
            crate::board::PTT_DOWN.store(false,Relaxed);
            crate::BEFORE_MASK_US.store(0,Relaxed);crate::AFTER_MASK.store(0,Relaxed);
            audio::AUTO_IRQ.store(false,Relaxed);audio::NEXT_HALF.store(u32::MAX,Relaxed);
            probe::WAKE_COST_US.store(0,Relaxed);probe::STAGE_COST_US.store(0,Relaxed);
            clock::MHZ.store(120,Relaxed);time::CYCLES.store(0,Relaxed);
            time::SAMPLE_CYCLES.store(0,Relaxed);time::PUBLISH_US.store(0,Relaxed);
            time::COST_US.store(40,Relaxed);time::STAGES.store(49,Relaxed);
            speech::configure(1);
            (speech::Playback::new(),Decoder::C4fmVoice(Voice{queued:true,more:true,..Voice::default()},0))
        }
        // The measured busy-receive case used 4205 us before codec admission.
        // Cheap setup and bounded work must progress, then defer at the reserve.
        let (mut playback,mut slot)=setup();let failures=speech::stats()[8];
        time::CYCLES.store(4205*120,Relaxed);
        speech::synthesize(&mut playback,&mut slot,1,0,0,true);
        if let Decoder::C4fmVoice(v,_)=&slot {
            assert_eq!(v.begins,1,"cheap staged begin must run after 4205 us of receive work");
            assert_eq!(v.calls,33);assert_eq!(v.progress,33);assert_eq!(v.stats.decoded,0);
        }
        assert_eq!(time::cycles(),5525*120);assert_eq!(speech::stats()[8],failures);
        time::CYCLES.store(0,Relaxed);
        speech::synthesize(&mut playback,&mut slot,1,0,0,true);
        if let Decoder::C4fmVoice(v,_)=&slot {
            assert_eq!(v.calls,49);assert_eq!(v.begins,1);assert_eq!(v.stats.decoded,1);
            assert!(v.queued,"completion leaves the next queued unit for another wake");
        }
        // A complete 49-call unit fits in one early wake despite the old15 cap.
        let (mut playback,mut slot)=setup();
        speech::synthesize(&mut playback,&mut slot,1,0,0,true);
        if let Decoder::C4fmVoice(v,_)=&slot {
            assert_eq!(v.calls,49);assert_eq!(v.begins,1);assert_eq!(v.stats.decoded,1);assert!(v.queued);
        }
        assert_eq!(time::cycles(),1960*120);
        // Both new setup and already-pending preparation defer at exactly5.5ms.
        for progress in [0,1] {
            let (mut playback,mut slot)=setup();
            if let Decoder::C4fmVoice(v,_)=&mut slot {v.progress=progress;}
            time::CYCLES.store(5500*120,Relaxed);
            speech::synthesize(&mut playback,&mut slot,1,0,0,true);
            if let Decoder::C4fmVoice(v,_)=&slot {assert_eq!(v.calls,0);assert_eq!(v.progress,progress);}
            assert_eq!(time::cycles(),5500*120);
        }
        // Even a broken zero-cost model cannot make this scheduler spin forever.
        let (mut playback,mut slot)=setup();
        time::COST_US.store(0,Relaxed);time::STAGES.store(1000,Relaxed);
        speech::synthesize(&mut playback,&mut slot,1,0,0,true);
        if let Decoder::C4fmVoice(v,_)=&slot {assert_eq!(v.calls,64);assert_eq!(v.begins,1);assert_eq!(v.stats.decoded,0);}
        assert_eq!(speech::stats()[8],failures);
    }
}
'''


def rust_function(text, signature):
    """Extract one ordinary Rust function, retaining its production body."""
    begin = text.index(signature)
    brace = text.index('{', begin)
    depth = 1
    end = brace + 1
    while depth and end < len(text):
        depth += (text[end] == '{') - (text[end] == '}')
        end += 1
    if depth:
        raise ValueError('Unclosed function: ' + signature)
    return text[begin:end]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path,
                        default=ROOT / 'overlay/firmware/src/tasks/speech.rs')
    parser.add_argument('--rustc', default='rustc', help='rustup rustc shim or command on PATH')
    parser.add_argument('--toolchain', default=TOOLCHAIN)
    args = parser.parse_args()
    source = args.source.resolve(strict=True)
    audio = source.parents[1] / 'hal/audio.rs'
    source_bytes, audio_bytes = source.read_bytes(), audio.read_bytes()
    source_text = source_bytes.decode('utf-8').replace('\r\n', '\n')
    audio_text = audio_bytes.decode('utf-8').replace('\r\n', '\n')
    refill = rust_function(audio_text, 'pub fn rx_refillable(')
    model = MODEL.replace('__SPEECH__', source_text).replace('__REFILLABLE__', refill)
    with tempfile.TemporaryDirectory(prefix='rt950-speech-scheduler-') as directory:
        directory = Path(directory)
        generated = directory / 'speech_scheduler.rs'
        executable = directory / ('speech_scheduler.exe' if os.name == 'nt' else 'speech_scheduler')
        generated.write_text(model, encoding='utf-8')
        subprocess.run([args.rustc, '+' + args.toolchain, '--edition=2024', '--test',
                        '--cfg', 'feature="rx-audio-probe"', str(generated),
                        '-o', str(executable)], check=True)
        subprocess.run([str(executable), '--test-threads=1'], check=True)
    print(json.dumps(dict(
        complete=True, source=str(source),
        source_sha256=hashlib.sha256(source_bytes).hexdigest(),
        normalized_source_sha256=hashlib.sha256(source_text.encode()).hexdigest(),
        audio_sha256=hashlib.sha256(audio_bytes).hexdigest(),
        toolchain=args.toolchain, tests=3, rescue_combinations=180,
        scope='Actual speech module and DMA-position guard; simulated Voice, clock, DMA and UART costs',
        timing_limit='Synthetic costs do not establish target instruction timing or hardware continuity',
    ), sort_keys=True))


if __name__ == '__main__':
    main()
