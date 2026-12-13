package org.safetie.app;

import android.content.*;
import android.security.keystore.*;
import android.util.Base64;
import java.io.File;
import java.security.KeyStore;
import java.util.Arrays;
import javax.crypto.*;
import javax.crypto.spec.GCMParameterSpec;

/** Opt-in Bluetooth session recovery. Never stores the login password. */
public final class ResumeReceiver extends BroadcastReceiver {
    private static final String ALIAS="SafeTie.Background.v1";
    private static SharedPreferences prefs(Context context){
        return context.getSharedPreferences("BluetoothRecovery",Context.MODE_PRIVATE);
    }
    static boolean enabled(Context context){return prefs(context).contains("wrapped");}
    static void forget(Context context){
        prefs(context).edit().clear().commit();
        SyncService.WORK.execute(()->{
            try{
                KeyStore store=KeyStore.getInstance("AndroidKeyStore");
                store.load(null);
                store.deleteEntry(ALIAS);
            }catch(Exception ignored){}
        });
    }
    static void enable(Context context)throws Exception{
        byte[] raw=new byte[32];
        try{
            if(!Bridge.background("",raw,false))throw new IllegalStateException();
            KeyGenerator generator=KeyGenerator.getInstance("AES","AndroidKeyStore");
            generator.init(new KeyGenParameterSpec.Builder(ALIAS,KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
            Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE,generator.generateKey());
            byte[] wrapped=cipher.doFinal(raw);
            if(!prefs(context).edit().putString("iv",Base64.encodeToString(cipher.getIV(),Base64.NO_WRAP))
                .putString("wrapped",Base64.encodeToString(wrapped,Base64.NO_WRAP)).commit())throw new IllegalStateException();
        }finally{Arrays.fill(raw,(byte)0);}
    }
    static boolean restore(Context context)throws Exception{
        SharedPreferences p=prefs(context);
        KeyStore store=KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
        cipher.init(Cipher.DECRYPT_MODE,store.getKey(ALIAS,null),
            new GCMParameterSpec(128,Base64.decode(p.getString("iv",""),Base64.DEFAULT)));
        byte[] raw=cipher.doFinal(Base64.decode(p.getString("wrapped",""),Base64.DEFAULT));
        try{
            return enabled(context) && Bridge.background(new File(context.getNoBackupFilesDir(),"profile.redb").getPath(),raw,true);
        }finally{Arrays.fill(raw,(byte)0);}
    }
    @Override public void onReceive(Context context,Intent intent){
        if(!Intent.ACTION_BOOT_COMPLETED.equals(intent.getAction())&&!Intent.ACTION_MY_PACKAGE_REPLACED.equals(intent.getAction()))return;
        if(enabled(context)){
            try{context.startForegroundService(new Intent(context,SyncService.class));}
            catch(RuntimeException ignored){ /* System may require a foreground start. */ }
        }
    }
}
