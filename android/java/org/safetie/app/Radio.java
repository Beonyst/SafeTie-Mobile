package org.safetie.app;

import android.bluetooth.*;
import org.json.JSONObject;
import java.io.*;
import java.util.UUID;
import java.util.concurrent.*;

/** A single user-selected paired route. BTP verifies the pinned contact. */
final class Radio implements Closeable {
    private Closeable active;
    private boolean closed;

    private synchronized <T extends Closeable> T own(T socket) throws IOException {
        if (closed) { socket.close(); throw new IOException("Cancelled"); }
        active = socket;
        return socket;
    }
    @Override public synchronized void close() {
        closed = true;
        if (active != null) {
            try { active.close(); } catch (IOException ignored) { }
        }
        active = null;
    }
    JSONObject sync(BluetoothAdapter adapter, BluetoothDevice selected, String id, boolean dial) throws Exception {
        String role = dial ? "dial" : "accept";
        String raw = Bridge.run("uuid", id, role).getString("uuid");
        UUID uuid = UUID.fromString(raw.replaceFirst("(.{8})(.{4})(.{4})(.{4})(.{12})", "$1-$2-$3-$4-$5"));
        ScheduledExecutorService timer = Executors.newSingleThreadScheduledExecutor();
        timer.schedule(this::close, 60, TimeUnit.SECONDS);
        try {
            if (selected.getBondState() != BluetoothDevice.BOND_BONDED) throw new IOException("Not paired");
            BluetoothSocket socket;
            if (dial) {
                socket = own(selected.createRfcommSocketToServiceRecord(uuid));
                socket.connect();
            } else {
                try (BluetoothServerSocket listener = own(adapter.listenUsingRfcommWithServiceRecord("SafeTie", uuid))) {
                    socket = own(listener.accept(30000));
                }
                if (!selected.equals(socket.getRemoteDevice())) throw new IOException("Wrong peer");
            }
            return Bridge.run("sync", id, role, "", new Bridge.Pipe(socket));
        } finally {
            close();
            timer.shutdownNow();
        }
    }
}
