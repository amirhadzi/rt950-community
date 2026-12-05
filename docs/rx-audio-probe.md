# Receive audio isolation probe

`rx-audio-probe` is an optional private experiment, excluded from release profiles.
It depends on `dv-metadata` and enables the authenticated line command interface.
It does not enable the general bench commands. Bench builds refuse to start it.

The purpose is to measure whether the audio DAC or speaker stage couples into the
BK4829 discriminator capture, and whether raw received digital noise reaches the
speaker alongside the local tone. A passing software test does not establish that
the analogue paths are isolated or that native speech playback is feasible.

Select a receive-only FM memory as the active slot, open its D-STAR or C4FM reader
in Signals, and wait for the flat receive route to settle. Disable watch and scan,
leave other exclusive modes, and disconnect speaker accessories. Start the normal
USB mode 1 audio capture first, with squelch 0 for continuous stream blocks.
The probe refuses if the actual AF output is not route 9, the exact selected
source is not published, the ADC is stopped, the active slot permits TX, a PTT is
held, a tone is playing, PC12 is high, or the speaker is already enabled.

Send `rxprobe start` over the authenticated line-command channel. Its response
only confirms queueing; `rxprobe` or `ui` reports the radio owner's decision.
The sequence is fixed:

| Elapsed time | DAC1 | Speaker stage |
| --- | --- | --- |
| 0 to 200 ms | Off | Off |
| 200 to 500 ms | 1 kHz triangle, 63 DAC counts peak to peak | Off |
| 500 to 800 ms | Same tone | On |
| 800 ms onward | Off | Normal receive arbitration resumes |

DAC1 uses the existing hardware triangle generator. It writes every DAC2 PA-drive
bit as zero. PC12 stays low; no microphone injection, ADC restart, AF mute, RF tune,
or persistent setting change is part of this sequence. The speaker stage uses the
same PB8/PE4 arbitration as ordinary playback. Start and both phase transitions
are serviced by the radio task, so recorded times, rather than nominal boundaries,
should be used to select waveform intervals. Normal radio scheduling can add delay;
this is not a hardware-timed emergency cutoff. A missed deadline cannot extend a
run by starting another phase after 800 ms.

`rxprobe stop`, any key, the knob, retuning, leaving the reader, changing mode or
starting another local sound cancels the run. A physical PTT is also checked at
every radio tick. PTT stops the probe and latches TX refusal until an explicit PTT
release is received and all physical PTT inputs are released. A remote or automatic
TX request during the run is refused and sets the same latch; a subsequent PTT
press and release clears it. Changing modes or sending `rxprobe stop` cannot clear
this refusal. A repeated start cannot extend a run.

The UI record is:

```
rxprobe phase=N stop=N source=N start=MS dac=MS speaker=MS end=MS txblock=N
```

Phase is 0 off, 1 baseline, 2 DAC with speaker off, 3 DAC with speaker on. Stop is
0 none, 1 complete, 2 requested, 3 key, 4 PTT, 5 route lost, 6 start refused, or
7 another command. Source and times are retained after completion; `dac` and
`speaker` remain zero if those phases were never reached. Times are 32-bit MCU
uptime milliseconds and wrap. The source is the existing packed slot/frequency ID.
The tone frequency is rounded by the hardware timer, as for ordinary beeps.

Compare the captured spectrum and amplitude across the three actual intervals.
Check USB block continuity and `decode late` before and after. USB mode 1 is the
12 kHz mu-law stream, with its stream-only AGC and low-pass filter; native digital
decoders receive the preceding 24 kHz mono PCM. The recording therefore measures
coupling through that stream path, not bit-for-bit native decoder samples. Do not
count probe intervals as reception evidence. Keep recordings and station settings
private.

Host tests cover phase boundaries, uptime wrap, late wakeups, repeated starts,
route loss, key/command cancellation, PTT latch and queued TX refusal, command
parsing, read-only classification and input ordering before a snapshot arrives.
Hardware routing and actual cancellation latency still require the controlled
handset test and the full ARM build, stack and fast-flash audits.
