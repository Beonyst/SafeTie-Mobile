package org.safetie.app;

import org.json.JSONObject;
import java.io.IOException;
import java.io.DataInputStream;
import java.io.OutputStream;
import android.bluetooth.BluetoothSocket;

/** The VM owns all buffers. Rust borrows the stream for one synchronous exchange. */
final class Bridge {
    static { System.loadLibrary("safetie_mobile"); }
    static native boolean background(String path,byte[] buffer,boolean restore);
    static native String frame(byte[] pixels,int side);
    private static native String call(String op, String a, String b, String c, Pipe pipe);

    static JSONObject run(String op, String a, String b, String c, Pipe pipe) throws Exception {
        JSONObject value = new JSONObject(call(op, a, b, c, pipe));
        if (value.has("error")) throw new IOException("Command failed");
        return value;
    }
    static JSONObject run(String op, String a, String b) throws Exception {
        return run(op, a, b, "", null);
    }

    static final class Pipe {
        private final DataInputStream input;
        private final OutputStream output;
        Pipe(BluetoothSocket s) throws IOException {
            input = new DataInputStream(s.getInputStream());
            output = s.getOutputStream();
        }
        public void readRecord(byte[] b) throws IOException { input.readFully(b); }
        public void sendRecord(byte[] b) throws IOException { output.write(b); output.flush(); }
    }
}
