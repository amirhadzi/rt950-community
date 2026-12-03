# Radio Deck for Android

An Android companion for the custom RT-950 Pro firmware. The phone uses the radio’s BLE Link service for tuning, decoded text, SSTV picture transfer and transmit controls. The radio handles the RF and signal processing. The app works offline and ships with a sample radio for trying the screens.

## Connect

Build the debug APK using the instructions below and install it on an Android 8.0 or newer phone with an up-to-date Android System WebView. Choose **Try demo** for a sample receiver, event log and downloadable SSTV test image.

Enable Bluetooth on the handset with **MENU 0 9 2 1**. Close any desktop console connected to the radio. In the app choose **Connect Bluetooth**, grant the requested scanning permission, and select the radio (usually named **walkie-talkie**). Enter the handset PIN if prompted. Android 8–11 may also require Location services to be enabled for a BLE scan.

The optional fast Bluetooth setting asks the module and firmware to switch to 115200 UART baud during connection. The app displays the negotiated rate when confirmed. Power cycling the radio’s Bluetooth module restores its initial baud rate. Actual image transfer time depends on the phone and radio. Keep the app open during a transfer.

## Use the deck

| Tool | Operation |
| --- | --- |
| Receiver | Read the active frequency, mode and signal meter. Select A, B or C, enter a frequency in MHz and tap Tune to switch that slot to VFO. |
| SSTV receive | Open the SSTV receiver on the tuned slot. Read slots, download a picture, then save the PNG in Android’s document picker. |
| SSTV upload | Choose a photo, review the 320 × 256 preview, then upload via BLE and confirm replacement of the one outgoing picture. The handset verifies the pixels before making the picture available. Cancelling after replacement starts leaves the outgoing slot empty. Restart the upload to fill it. The other three slots hold received pictures. |
| SSTV transmit | Select a stored picture or the handset callsign test card, choose Robot 36, Martin M1, Scottie S1 or PD90, and review the slot and dial frequency. Transmit issues the handset’s Send action. Stop TX or the handset Back key stops the transmission. The radio’s regional, timeout, build and Dry TX settings apply. |
| PSK31, RTTY and Morse | Choose a reader for the active VHF/UHF FM or NFM slot. The app opens the radio’s Signals screen and follows its text. For HF, choose USB or LSB and a decoder in the handset HF options, then tap Read handset HF decoder. |
| Pager | Select POCSAG 1200, POCSAG 2400 or FLEX 1600/2, enter the receive frequency, and tap Start pager. The radio assigns slot C to pager reception. The existing handset capcode filter applies. |
| Event log | Read the latest records, load older pages or follow live while the app is open. Filter by source and export the visible records as JSON. |

Older Link firmware can provide the features it implements. Bluetooth picture uploads require the custom SSTV capability. Pager setup requires line commands, and digital readers require a firmware build containing those decoders. The demo uses labelled sample data and never operates a radio.

## Pager status

Open **Decoders** and refresh **Pager status** when you want a snapshot. The panel reads the handset's current full screen report without navigating its menus or changing receiver settings. **Home** can report accepted pages since boot. To see receiver counters, open **RX quality** on the handset and select **Pager FIFO** or **Pager ADC** before refreshing.

The panel shows counters present in the current report. It reports when counters are unavailable or a refresh is interrupted. A zero means the handset reported a zero count. Header detections and queued candidates describe receiver activity. To read accepted pager messages, open **Log** and select the **Pager** filter. [Counter definitions](../../docs/reception-quality.md)

## Build

Open this directory in Android Studio with JDK 17 and Android SDK Platform 37. The command-line debug build is `gradlew.bat assembleDebug` on Windows or `bash gradlew assembleDebug` on Linux. The APK appears in `app/build/outputs/apk/debug/`. Keep the sibling `remote-console` directory in place. Gradle packages its existing Link protocol, data parsers and demo with the mobile UI.

From the repository root, run `node --test companions/android/test/*.test.mjs companions/remote-console/*.test.mjs` for the JavaScript transfer and protocol checks. These use synthetic data and simulated transport. Device-side BLE transfer and timing still require testing with a phone and radio.

To check a signed APK before transferring it to a phone, run `java -cp "<Android SDK>/build-tools/<version>/lib/apksigner.jar" test/VerifyRadioApk.java <path-to-apk>` from this directory using JDK 17. This checks the signature and reads the activity and Bluetooth permission flags from the APK's compiled manifest.

Use a compatible Community firmware build for Bluetooth picture upload. Radio Deck enables upload when the handset advertises the capability over Bluetooth. [Firmware build instructions](../../README.md)

## Bluetooth picture protocol

Link capability bit 0x08 announces custom message 0x65 on Bluetooth. It uses the existing frame checks, session authentication and flash job queue. Every operation targets send slot zero. The app resizes photos to 320 × 256 and sends little-endian RGB565 pixels with letterboxing.

| Request payload (little endian) | Result |
| --- | --- |
| 00 | Invalidate the previous picture by erasing the header sector. |
| 01 + u16 step | Erase pixel sectors in steps 1 through 40. |
| 01 + u16 step + 64 pixel bytes | Program steps 41 through 2600 in order. The most recently acknowledged step may be repeated after an acknowledgement is lost. |
| 02 + u32 pixel CRC-32 + 0–16 printable ASCII name bytes | Verify stored pixels, then queue the complete picture header. The client reads the header back and checks its CRC identifier and dimensions. |
| 03 | Abandon the transfer. A fresh connection or a 30-second idle upload also releases the session. |

An upload never keys the transmitter. Interrupted transfers restart at step zero. The raw flash write command retains its original cable restriction.
