package uk.g0hvr.radiodeck;

import android.app.AlertDialog;
import android.bluetooth.*;
import android.bluetooth.le.*;
import android.os.*;
import android.content.*;
import android.util.Base64;
import android.widget.ArrayAdapter;
import java.util.*;

// All state belongs to the main looper. Each Android callback checks its connection identity.
final class BleLink {
    private static UUID uuid(int shortId) {
        return UUID.fromString(String.format(Locale.ROOT, "0000%04x-0000-1000-8000-00805f9b34fb", shortId));
    }
    private static final UUID SERVICE = uuid(0xffe0), DATA = uuid(0xffe1), CCC = uuid(0x2902);
    final DeckActivity host;
    final Handler loop = new Handler(Looper.getMainLooper());
    int session, writer;
    BluetoothGatt gatt;
    BluetoothGattCharacteristic data, fastControl, writingTo;
    BluetoothLeScanner scanner;
    ScanCallback scan;
    AlertDialog picker;
    Runnable deadline;
    byte[] outgoing;
    int offset, next;
    boolean ready;

    BleLink(DeckActivity host) { this.host = host; }
    void watchdog(long ms, String message) {
        disarm();
        deadline = () -> fail(message);
        loop.postDelayed(deadline, ms);
    }
    void disarm() { if (deadline != null) loop.removeCallbacks(deadline); deadline = null; }

    void open(int id) {
        close();
        session = id;
        if (!host.bluetoothPermissions()) return;
        discover();
    }

    void discover() {
        if (session == 0) return;
        try {
            BluetoothManager manager = (BluetoothManager)host.getSystemService(Context.BLUETOOTH_SERVICE);
            BluetoothAdapter adapter = manager == null ? null : manager.getAdapter();
            if (adapter == null || !adapter.isEnabled()) { fail("Turn on Bluetooth on the phone and radio."); return; }
            scanner = adapter.getBluetoothLeScanner();
            if (scanner == null) { fail("The Bluetooth scanner is unavailable."); return; }
            int id = session;
            List<BluetoothDevice> devices = new ArrayList<>();
            ArrayAdapter<String> names = new ArrayAdapter<>(host, android.R.layout.simple_list_item_1);
            picker = new AlertDialog.Builder(host).setTitle("Select your RT-950 Pro")
                .setAdapter(names, (dialog, which) -> {
                    if (session != id) return;
                    stopScan();
                    try {
                        gatt = devices.get(which).connectGatt(host, false, callback, BluetoothDevice.TRANSPORT_LE);
                        if (gatt == null) fail("Could not open the radio.");
                        else watchdog(15000, "The radio did not finish connecting.");
                    } catch (RuntimeException e) { fail(e.getMessage()); }
                }).setNegativeButton("Cancel", (dialog, which) -> fail("Scan cancelled."))
                .setOnCancelListener(dialog -> fail("Scan cancelled.")).create();
            picker.show();
            scan = new ScanCallback() {
                @Override public void onScanResult(int type, ScanResult result) {
                    if (session != id || scan != this) return;
                    BluetoothDevice device = result.getDevice();
                    if (devices.contains(device)) return;
                    devices.add(device);
                    String name = device.getName();
                    names.add((name == null ? "Bluetooth radio" : name) + "  ·  " + device.getAddress());
                }
                @Override public void onScanFailed(int code) {
                    if (session == id && scan == this) fail("Bluetooth scan failed (" + code + ").");
                }
            };
            scanner.startScan(Collections.singletonList(new ScanFilter.Builder()
                .setServiceUuid(new ParcelUuid(SERVICE)).build()),
                new ScanSettings.Builder().setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY).build(), scan);
            watchdog(45000, "No radio selected. Enable radio Bluetooth in MENU 0 9 2 1 and scan again.");
        } catch (RuntimeException e) { fail(e.getMessage()); }
    }

    void stopScan() {
        disarm();
        if (scanner != null && scan != null) {
            try { scanner.stopScan(scan); } catch (RuntimeException ignored) {}
        }
        scan = null;
        scanner = null;
        if (picker != null) picker.dismiss();
        picker = null;
    }

    final BluetoothGattCallback callback = new BluetoothGattCallback() {
        @Override public void onConnectionStateChange(BluetoothGatt g, int status, int state) {
            loop.post(() -> {
                if (g != gatt) return;
                try {
                    if (status != 0 || state == BluetoothProfile.STATE_DISCONNECTED) fail("Radio disconnected (" + status + ").");
                    else if (state == BluetoothProfile.STATE_CONNECTED && !g.discoverServices()) fail("Service discovery failed.");
                } catch (RuntimeException e) { fail(e.getMessage()); }
            });
        }
        @Override public void onServicesDiscovered(BluetoothGatt g, int status) {
            loop.post(() -> {
                if (g != gatt) return;
                try {
                    BluetoothGattService svc = g.getService(SERVICE);
                    data = svc == null ? null : svc.getCharacteristic(DATA);
                    BluetoothGattService ctl = g.getService(uuid(0xff30));
                    fastControl = svc == null ? null : svc.getCharacteristic(uuid(0xff31));
                    if (fastControl == null && ctl != null) fastControl = ctl.getCharacteristic(uuid(0xff31));
                    BluetoothGattDescriptor ccc = data == null ? null : data.getDescriptor(CCC);
                    if (status != 0 || ccc == null || (data.getProperties() & 12) == 0 || !g.setCharacteristicNotification(data, true)) {
                        fail("Radio Link service FFE0/FFE1 is unavailable."); return;
                    }
                    ccc.setValue(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE);
                    if (!g.writeDescriptor(ccc)) fail("Radio notification setup failed.");
                } catch (RuntimeException e) { fail(e.getMessage()); }
            });
        }
        @Override public void onDescriptorWrite(BluetoothGatt g, BluetoothGattDescriptor desc, int status) {
            loop.post(() -> {
                if (g != gatt || !CCC.equals(desc.getUuid())) return;
                if (status != 0) { fail("Radio refused notifications."); return; }
                disarm(); ready = true;
                host.event("open", session, fastControl != null && (fastControl.getProperties() & BluetoothGattCharacteristic.PROPERTY_WRITE) != 0 ? "fast" : "");
            });
        }
        @Override public void onCharacteristicChanged(BluetoothGatt g, BluetoothGattCharacteristic c) {
            byte[] bytes = c.getValue().clone();
            loop.post(() -> { if (g == gatt && DATA.equals(c.getUuid()) && ready)
                host.event("bytes", session, Base64.encodeToString(bytes, Base64.NO_WRAP)); });
        }
        @Override public void onCharacteristicWrite(BluetoothGatt g, BluetoothGattCharacteristic c, int status) {
            loop.post(() -> {
                if (g != gatt || outgoing == null || c != writingTo) return;
                if (status != 0) { fail("Radio write failed (" + status + ")."); return; }
                offset = next;
                if (offset < outgoing.length) loop.postDelayed(() -> { if (g == gatt) chunk(); }, 25);
                else { disarm(); outgoing = null; host.event("written", writer, ""); }
            });
        }
    };

    void write(int id, int request, String encoded, boolean control) {
        if (session != id || !ready || outgoing != null) {
            host.event("error", request, "Bluetooth link is unavailable or busy."); return;
        }
        try {
            outgoing = Base64.decode(encoded, Base64.DEFAULT);
            writingTo = control ? fastControl : data;
            writer = request;
            if (control && (writingTo == null || outgoing.length != 20 || outgoing[0] != 63 || outgoing[1] != 63 ||
                outgoing[2] != 63 || outgoing[3] != 63 || outgoing[4] != 2)) { fail("Invalid speed negotiation."); return; }
            if (outgoing.length == 0 || outgoing.length > 256) { fail("Invalid Link frame length."); return; }
            offset = 0;
            watchdog(6000, "Bluetooth write timed out."); chunk();
        } catch (RuntimeException e) { fail(e.getMessage()); }
    }
    void chunk() {
        try {
            next = Math.min(offset + 20, outgoing.length);
            writingTo.setWriteType((writingTo.getProperties() & BluetoothGattCharacteristic.PROPERTY_WRITE) != 0
                ? BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT : BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE);
            writingTo.setValue(Arrays.copyOfRange(outgoing, offset, next));
            if (!gatt.writeCharacteristic(writingTo)) fail("Android could not queue the Bluetooth write.");
        } catch (RuntimeException e) { fail(e.getMessage()); }
    }
    void fail(String message) {
        int id = session;
        String reason = message == null ? "Bluetooth unavailable." : message;
        close();
        if (id != 0) host.event("closed", id, reason);
    }
    void close() {
        if (outgoing != null) host.event("error", writer, "Bluetooth write interrupted.");
        session = 0; ready = false; outgoing = null; fastControl = null; writingTo = null;
        stopScan();
        BluetoothGatt old = gatt; gatt = null; data = null;
        if (old != null) {
            try { old.disconnect(); } catch (RuntimeException ignored) {}
            try { old.close(); } catch (RuntimeException ignored) {}
        }
    }
}
