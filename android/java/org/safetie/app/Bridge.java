package org.safetie.app;

import org.json.JSONObject;
import org.json.JSONArray;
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

    // Called on WORK. Each numeric entry references this exact immutable snapshot.
    static JSONObject update(JSONObject base,String peer,String message) throws Exception {
        JSONArray before=base.getJSONArray("history");
        StringBuilder revisions=new StringBuilder();
        for(int i=0;i<before.length();i++){
            if(i>0)revisions.append(',');
            revisions.append(before.getJSONObject(i).getString("revision"));
        }
        JSONObject next=peer==null ? run("changes",revisions.toString(),"")
            : run("send",peer,message,revisions.toString(),null);
        JSONArray rows=next.getJSONArray("history");
        int prefix=0;
        for(int i=0;i<rows.length();i++){
            Object row=rows.get(i);
            if(row instanceof Number){
                int index=rows.getInt(i);
                rows.put(i,before.getJSONObject(index));
                if(index==i&&prefix==i)prefix++;
            }
        }
        if(prefix==before.length())next.put("appendFrom",prefix);
        if(prefix==before.length() && prefix==rows.length() && next.getJSONArray("contacts").toString().equals(base.getJSONArray("contacts").toString()))
            return base;
        return next;
    }

    static final class Pipe {
        private final DataInputStream input;
        private final OutputStream output;
        private volatile long lastProgress=android.os.SystemClock.elapsedRealtime();
        boolean stalled(long now){return now-lastProgress>=30000;}
        Pipe(BluetoothSocket s) throws IOException {
            input = new DataInputStream(s.getInputStream());
            output = s.getOutputStream();
        }
        public void readRecord(byte[] b) throws IOException { input.readFully(b); lastProgress=android.os.SystemClock.elapsedRealtime(); }
        public void sendRecord(byte[] b) throws IOException { output.write(b); output.flush(); lastProgress=android.os.SystemClock.elapsedRealtime(); }
    }
}
