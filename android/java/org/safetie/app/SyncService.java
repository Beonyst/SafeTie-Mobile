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
    private static MainActivity visible;
    private static boolean requested;
    private static int epoch;
    private static final String OPEN_CHAT="org.safetie.app.OPEN_CHAT.";

    static void attach(MainActivity activity){
        visible=activity;
        // Remove the untagged, non-routable notification from older versions.
        activity.getSystemService(NotificationManager.class).cancel(INBOX);
    }
    static void detach(MainActivity activity){if(visible==activity)visible=null;}
    static boolean keeping(){return requested && active!=null;}
    static Radio connect(Context context,BluetoothAdapter adapter,JSONArray contacts){
        Context app=context.getApplicationContext();
        if(active==null){
            final int token=++epoch;
            active=new Radio(adapter,()->WORK.execute(()->{
                try{
                    JSONArray chats=Bridge.run("arrivals","","").getJSONArray("chats");
                    MAIN.post(()->{
                        if(token!=epoch)return;
                        for(int i=0;i<chats.length();i++)notifyMessage(app,chats.optString(i));
                        if(visible!=null)visible.refresh();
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
            NotificationManager manager=context.getSystemService(NotificationManager.class);
            for(android.service.notification.StatusBarNotification n:manager.getActiveNotifications()){
                if(n.getId()==INBOX)manager.cancel(n.getTag(),INBOX);
            }
            WORK.execute(()->{try{Bridge.run("lock","","");}catch(Exception ignored){}});
        }
    }
    private static void failed(Context context){
        requested=false;
        Toast.makeText(context,"Фоновый обмен недоступен. Проверьте разрешения Bluetooth.",Toast.LENGTH_LONG).show();
        if(visible==null)disconnect(context,true);
    }
    static void read(Context context,String chat){
        context.getSystemService(NotificationManager.class).cancel(chat,INBOX);
    }
    static String target(Intent intent){
        String action=intent.getAction();
        if(action==null||!action.startsWith(OPEN_CHAT))return null;
        String id=action.substring(OPEN_CHAT.length());
        return id.matches("[0-9a-f]{64}")?id:null;
    }
    private static Notification.Builder card(Context c,String channel,String chat){
        Intent launch=new Intent(c,MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP|Intent.FLAG_ACTIVITY_SINGLE_TOP);
        // Intent extras do not distinguish PendingIntents. Use one action per chat.
        if(chat!=null)launch.setAction(OPEN_CHAT+chat);
        PendingIntent open=PendingIntent.getActivity(c,0,launch,PendingIntent.FLAG_IMMUTABLE|PendingIntent.FLAG_UPDATE_CURRENT);
        return new Notification.Builder(c,channel).setSmallIcon(R.drawable.notify)
            .setContentIntent(open).setVisibility(Notification.VISIBILITY_PRIVATE);
    }
    static void notifyMessage(Context app,String chat){
        if(visible!=null&&visible.reading(chat))return;
        if(Build.VERSION.SDK_INT>=33 && app.checkSelfPermission("android.permission.POST_NOTIFICATIONS")!=PackageManager.PERMISSION_GRANTED)return;
        NotificationManager manager=app.getSystemService(NotificationManager.class);
        try{
            manager.createNotificationChannel(new NotificationChannel(MESSAGES,"Новые сообщения",NotificationManager.IMPORTANCE_DEFAULT));
            manager.notify(chat,INBOX,card(app,MESSAGES,chat).setContentTitle("SafeTie")
                .setContentText("Новое сообщение").setCategory(Notification.CATEGORY_MESSAGE).setOnlyAlertOnce(true).build());
        }catch(SecurityException ignored){ /* Notification permission revoked. */ }
    }
    @Override public int onStartCommand(Intent intent,int flags,int startId){
        boolean recovery=ResumeReceiver.enabled(this);
        if(!keeping()&&!recovery){stopSelf(startId);return START_NOT_STICKY;}
        try{
            getSystemService(NotificationManager.class).createNotificationChannel(
                new NotificationChannel(STATUS,"Фоновый обмен",NotificationManager.IMPORTANCE_LOW));
            startForeground(RUNNING,card(this,STATUS,null).setContentTitle("SafeTie")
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
