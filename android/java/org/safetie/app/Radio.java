package org.safetie.app;

import android.bluetooth.*;
import org.json.*;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import android.os.SystemClock;

/** Keep listening while unlocked. Only the side that initiated a meeting redials. */
final class Radio implements Closeable {
    private static final UUID SERVICE=UUID.fromString("51983c3d-766e-433e-b748-7b0e12cc98a3");
    private final BluetoothAdapter adapter;
    private final Runnable changed;
    private final Set<Closeable> handles=ConcurrentHashMap.newKeySet();
    private final ScheduledExecutorService timer=Executors.newSingleThreadScheduledExecutor();
    private final ScheduledExecutorService sender=Executors.newSingleThreadScheduledExecutor();
    private volatile JSONArray contacts=new JSONArray();
    private volatile boolean closed;
    private volatile String code="";
    private volatile long until;
    private int index;
    Radio(BluetoothAdapter a,Runnable callback){
        adapter=a;changed=callback;
        new Thread(this::listen,"SafeTie listener").start();
        sender.scheduleWithFixedDelay(this::tick,1,6,TimeUnit.SECONDS);
    }
    void update(JSONArray list){contacts=list;}
    void invite(String value){code=value;until=SystemClock.elapsedRealtime()+120000;}
    void cancelInvite(){until=0;code="";}
    private void listen(){
        while(!closed){
            try(BluetoothServerSocket server=adapter.listenUsingInsecureRfcommWithServiceRecord("SafeTie",SERVICE)){
                handles.add(server);
                try{
                    while(!closed){
                        BluetoothSocket s=server.accept();
                        String secret=SystemClock.elapsedRealtime()<until?code:"";
                        try{if(exchange(s,"",secret,false))cancelInvite();}
                        catch(Exception ignored){}
                    }
                }finally{handles.remove(server);}
            }catch(Exception e){
                try{Thread.sleep(1500);}catch(InterruptedException stop){return;}
            }
        }
    }
    private boolean exchange(BluetoothSocket s,String id,String secret,boolean dial)throws Exception{
        handles.add(s);
        try(BluetoothSocket connection=s){
            if(closed)throw new IOException();
            // Bound connection setup and idle time without cutting off active files.
            long start=SystemClock.elapsedRealtime();
            java.util.concurrent.atomic.AtomicReference<Bridge.Pipe> activePipe=new java.util.concurrent.atomic.AtomicReference<>();
            ScheduledFuture<?> timeout=timer.scheduleAtFixedRate(()->{
                long now=SystemClock.elapsedRealtime();
                Bridge.Pipe pipe=activePipe.get();
                if(pipe==null||pipe.stalled(now)||now-start>=300000){
                    try{s.close();}catch(IOException ignored){}
                }
            },30,5,TimeUnit.SECONDS);
            boolean connected=false;
            try{
                if(dial)connection.connect();
                connected=true;
                String address=dial?s.getRemoteDevice().getAddress():"";
                Bridge.Pipe pipe=new Bridge.Pipe(s);
                activePipe.set(pipe);
                JSONObject result=Bridge.run("auto",id,secret,address,pipe);
                return result.optBoolean("joined");
            }finally{
                timeout.cancel(false);
                // A disconnect may follow a committed incoming message.
                if(connected&&!closed)changed.run();
            }
        }finally{handles.remove(s);}
    }
    void meet(BluetoothDevice d,String id,String secret,Runnable error){
        sender.execute(()->{
            try{exchange(d.createInsecureRfcommSocketToServiceRecord(SERVICE),id,secret,true);}
            catch(Exception e){if(!closed)error.run();}
        });
    }
    private void tick(){
        JSONArray list=contacts;
        for(int i=0;i<list.length()&&!closed;i++){
            JSONObject item=list.optJSONObject(Math.floorMod(index++,list.length()));
            String mac=item.optString("route");
            if(!BluetoothAdapter.checkBluetoothAddress(mac))continue;
            try{
                BluetoothDevice peer=adapter.getRemoteDevice(mac);
                exchange(peer.createInsecureRfcommSocketToServiceRecord(SERVICE),item.optString("id"),"",true);
            }catch(Exception ignored){}
            break;
        }
    }
    @Override public void close(){
        closed=true;cancelInvite();
        for(Closeable socket:handles)try{socket.close();}catch(IOException ignored){}
        sender.shutdownNow();timer.shutdownNow();
    }
}
