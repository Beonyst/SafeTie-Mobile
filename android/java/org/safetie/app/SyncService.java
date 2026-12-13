package org.safetie.app;

import android.app.*;
import android.bluetooth.BluetoothAdapter;
import android.content.*;
import android.content.pm.PackageManager;
import android.os.*;
import android.widget.Toast;
import java.util.concurrent.*;
import org.json.JSONArray;

/** One radio per unlocked process. Only the visible activity subscribes to UI updates. */
public final class SyncService extends Service {
    private static final String STATUS="bluetooth", MESSAGES="messages";
    private static final int RUNNING=20, INBOX=21;
    private static final Handler MAIN=new Handler(Looper.getMainLooper());
    static final ExecutorService WORK=Executors.newSingleThreadExecutor(
        r -> new Thread(null,r,"SafeTie",8*1024*1024));
    private static Radio active;
    private static Runnable visible;
    private static boolean requested;
    private static int epoch;
    private static long seen;

    static void attach(Runnable callback){visible=callback;}
    static void detach(Runnable callback){if(visible==callback)visible=null;}
    static boolean keeping(){return requested && active!=null;}
    static Radio connect(Context context,BluetoothAdapter adapter,JSONArray contacts){
        Context app=context.getApplicationContext();
        if(active==null){
            final int token=++epoch;
            active=new Radio(adapter,()->WORK.execute(()->{
                try{
                    long count=Bridge.run("arrivals","","").getLong("count");
                    MAIN.post(()->{
                        if(token!=epoch)return;
                        if(count>seen){
                            seen=count;
                            notifyMessage(app);
                        }
                        if(visible!=null)visible.run();
                    });
                }catch(Exception ignored){ /* Profile already closed. */ }
            }));
        }
        active.update(contacts);
        return active;
    }
    static void background(Context context,boolean enable){
        Intent service=new Intent(context,SyncService.class);
        if(!enable){
            requested=false;
            context.stopService(service);
        }else if(active!=null && !requested){
            requested=true;
            try{context.startForegroundService(service);}
            catch(RuntimeException e){failed(context);}
        }
    }
    static void disconnect(Context context,boolean logout){
        background(context,false);
        epoch++;
        if(active!=null)active.close();
        active=null;
        if(logout){
            seen=0;
            context.getSystemService(NotificationManager.class).cancel(INBOX);
            WORK.execute(()->{try{Bridge.run("lock","","");}catch(Exception ignored){}});
        }
    }
    private static void failed(Context context){
        requested=false;
        Toast.makeText(context,"Фоновый обмен недоступен. Проверьте разрешения Bluetooth.",Toast.LENGTH_LONG).show();
        if(visible==null)disconnect(context,true);
    }
    private static Notification.Builder card(Context c,String channel){
        Intent launch=new Intent(c,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP|Intent.FLAG_ACTIVITY_SINGLE_TOP);
        PendingIntent open=PendingIntent.getActivity(c,0,launch,PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Builder(c,channel).setSmallIcon(R.drawable.notify)
            .setContentIntent(open).setVisibility(Notification.VISIBILITY_PRIVATE);
    }
    private static void notifyMessage(Context app){
        if(Build.VERSION.SDK_INT>=33 && app.checkSelfPermission("android.permission.POST_NOTIFICATIONS")!=PackageManager.PERMISSION_GRANTED)return;
        NotificationManager manager=app.getSystemService(NotificationManager.class);
        try{
            manager.createNotificationChannel(new NotificationChannel(MESSAGES,"Новые сообщения",NotificationManager.IMPORTANCE_DEFAULT));
            manager.notify(INBOX,card(app,MESSAGES).setContentTitle("SafeTie")
                .setContentText("Новое сообщение").setCategory(Notification.CATEGORY_MESSAGE).setAutoCancel(true).build());
        }catch(SecurityException ignored){ /* Notification permission revoked. */ }
    }
    @Override public int onStartCommand(Intent intent,int flags,int startId){
        boolean recovery=ResumeReceiver.enabled(this);
        if(!keeping()&&!recovery){stopSelf(startId);return START_NOT_STICKY;}
        try{
            getSystemService(NotificationManager.class).createNotificationChannel(
                new NotificationChannel(STATUS,"Фоновый обмен",NotificationManager.IMPORTANCE_LOW));
            startForeground(RUNNING,card(this,STATUS).setContentTitle("SafeTie")
                .setContentText("Обмен по Bluetooth включён").setOngoing(true)
                .setCategory(Notification.CATEGORY_SERVICE).build());
        }catch(RuntimeException e){failed(this);stopSelf(startId);return START_NOT_STICKY;}
        if(active==null && recovery){
            requested=true;
            int token=epoch;
            WORK.execute(()->{
                try{
                    if(!ResumeReceiver.restore(this))throw new IllegalStateException();
                    JSONArray list=Bridge.run("list","","").getJSONArray("contacts");
                    MAIN.post(()->{
                        if(token!=epoch||!requested||active!=null)return;
                        BluetoothAdapter adapter=getSystemService(android.bluetooth.BluetoothManager.class).getAdapter();
                        if(adapter==null||!ResumeReceiver.enabled(this)){failed(this);stopSelf(startId);return;}
                        connect(this,adapter,list);
                    });
                }catch(Exception e){
                    MAIN.post(()->{
                        if(token==epoch&&active==null){requested=false;stopSelf(startId);}
                    });
                }
            });
        }
        return recovery?START_STICKY:START_NOT_STICKY;
    }
    @Override public IBinder onBind(Intent intent){return null;}
}
