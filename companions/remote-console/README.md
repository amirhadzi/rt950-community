# RT-950 Pro Remote

## Open in Chrome

From the project root in PowerShell, run:

```powershell
.\companions\remote-console\launch.ps1
```

Open [http://localhost:8765/](http://localhost:8765/) in desktop Chrome. Leave the terminal open while using the app and press Ctrl+C there to stop it. The server listens only on this computer. It serves the app files, and Chrome handles the radio connection directly. You can also run `python companions/remote-console/serve.py` from the project root.

## Connect the radio

- **USB.** Close other apps using the programming cable. Use `MENU 0 9 2 3` to set the radio's cable port to `Auto` or `Link` if needed. Choose the cable in Chrome's serial picker.
- **Bluetooth.** Enable it with `MENU 0 9 2 1` on the radio, then select `walkie-talkie` in Chrome's Bluetooth picker. Supply the radio PIN if the link asks for it. **Reconnect Bluetooth** reuses the selected device while the page stays open.
- **Demo.** Use the built-in demo to try the controls without choosing a radio.

The Signals analyser and repeater finder require firmware that includes those tools. The dashboard reads the radio's own screen state, and the keypad can navigate its menus. For a drawing of a menu or tool, select **Draw firmware screen**. The protocol reports text and rectangles, so graphics that depend on device pixels can differ from the physical display.

## Receive and decode

- **Signals** shows live RF level, burst readings, pulse width and gap estimates, and the firmware's Morse readout.
- **Decode log** reads stored events and follows new ones as they arrive. Export JSON to save the decoded records currently visible to the app.
- **SSTV** opens the receiver and reads the four image slots. Open a stored picture to preview and save it as PNG. Receiving happens on the radio.
- **Receive audio** uses USB at 230400 baud. It plays the radio's mono 12 kHz stream and can save the first five minutes as PCM WAV. Stopping audio restores the previous USB baud rate.

**Try fast BLE** is off by default. Power Bluetooth off and back on at the radio to return its module to 9,600 baud after a fast session. Connect one client to the radio's Bluetooth link at a time. The dashboard shows the UART rate when it can verify it and measures received wire bytes per second. Browser throughput depends on the adapter and radio. BLE carries already-decoded events and stored images. Continuous receiver audio uses USB.

Bluetooth refreshes use the radio's single-reply status and receiver state for the active screen, slots, and signal levels. Turn on **Full screen over Bluetooth** to read detailed menus and RF tools. If a page times out, the console returns to live status. The throughput display keeps updating while the app waits for a reply.

## Pager status

Choose **Pager status** in the tool list and refresh for an on-demand full report over USB or Bluetooth. The handset remains on its current screen. **Home** can report accepted pages since boot. To see receiver counters, open **RX quality** on the handset and select **Pager FIFO** or **Pager ADC** before refreshing.

The panel shows counters present in the current report. It reports when counters are unavailable or a refresh is interrupted. A zero means the handset reported a zero count. Header detections and queued candidates describe receiver activity. Accepted pager records appear in **Decode log**. [Counter definitions](../../docs/reception-quality.md)

## Tests

From the repository root, run `node --test companions/remote-console/*.test.mjs`. The demo provides browser checks for tuning, pulse and Morse readback, the decode log and SSTV. The Node tests use synthetic data and simulated transport. Device-side testing remains separate. [Radio Deck for Android](../android/README.md)
