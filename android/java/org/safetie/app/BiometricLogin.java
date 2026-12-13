package org.safetie.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.SharedPreferences;
import android.hardware.biometrics.BiometricPrompt;
import android.hardware.fingerprint.FingerprintManager;
import android.os.Build;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import java.io.File;
import java.io.IOException;
import java.security.KeyStore;
import java.util.Arrays;
import java.util.function.Consumer;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.spec.GCMParameterSpec;
import org.json.JSONObject;

/** Separate from unattended Bluetooth recovery. Each key use requires authentication. */
final class BiometricLogin {
    private static final String ALIAS="SafeTie.Login.v1";
    private static SharedPreferences prefs(Context c){
        return c.getSharedPreferences(ALIAS,Context.MODE_PRIVATE);
    }
    static boolean enabled(Context c){return prefs(c).contains("wrapped");}
    private static KeyStore store() throws Exception {
        KeyStore store=KeyStore.getInstance("AndroidKeyStore");
        store.load(null);
        return store;
    }
    static void forget(Context c) throws Exception {
        store().deleteEntry(ALIAS);
        if(!prefs(c).edit().clear().commit())throw new IOException();
    }
    static Cipher prepare(Context c,boolean enroll) throws Exception {
        Cipher cipher=Cipher.getInstance("AES/GCM/NoPadding");
        if(enroll){
            KeyGenParameterSpec.Builder spec=new KeyGenParameterSpec.Builder(ALIAS,
                KeyProperties.PURPOSE_ENCRYPT|KeyProperties.PURPOSE_DECRYPT)
                .setKeySize(256).setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setUserAuthenticationRequired(true).setInvalidatedByBiometricEnrollment(true);
            if(Build.VERSION.SDK_INT>=30)
                spec.setUserAuthenticationParameters(0,KeyProperties.AUTH_BIOMETRIC_STRONG);
            KeyGenerator generator=KeyGenerator.getInstance("AES","AndroidKeyStore");
            generator.init(spec.build());
            cipher.init(Cipher.ENCRYPT_MODE,generator.generateKey());
        }else{
            byte[] iv=Base64.decode(prefs(c).getString("iv",""),Base64.NO_WRAP);
            cipher.init(Cipher.DECRYPT_MODE,store().getKey(ALIAS,null),new GCMParameterSpec(128,iv));
        }
        return cipher;
    }
    static JSONObject finish(Context c,File db,boolean enroll,Cipher cipher) throws Exception {
        if(enroll){
            byte[] key=new byte[32];
            try{
                if(!Bridge.background("",key,false))throw new IOException();
                byte[] wrapped=cipher.doFinal(key);
                if(!prefs(c).edit().putString("iv",Base64.encodeToString(cipher.getIV(),Base64.NO_WRAP))
                    .putString("wrapped",Base64.encodeToString(wrapped,Base64.NO_WRAP)).commit())
                    throw new IOException();
                return new JSONObject();
            }finally{Arrays.fill(key,(byte)0);}
        }
        byte[] key=cipher.doFinal(Base64.decode(prefs(c).getString("wrapped",""),Base64.NO_WRAP));
        try{
            if(!Bridge.background(db.getPath(),key,true))throw new IOException();
            return Bridge.run("list","","");
        }finally{Arrays.fill(key,(byte)0);}
    }
    static void prompt(Activity a,Cipher cipher,CancellationSignal cancel,Consumer<Cipher> done){
        if(Build.VERSION.SDK_INT>=28){
            Modern.show(a,cipher,cancel,done);
            return;
        }
        FingerprintManager manager=a.getSystemService(FingerprintManager.class);
        if(manager==null||!manager.hasEnrolledFingerprints()){done.accept(null);return;}
        AlertDialog dialog=new AlertDialog.Builder(a).setTitle("SafeTie")
            .setMessage("Приложите палец к датчику")
            .setNegativeButton("Отмена",(d,i)->cancel.cancel())
            .setOnCancelListener(d->cancel.cancel()).show();
        manager.authenticate(new FingerprintManager.CryptoObject(cipher),cancel,0,
            new FingerprintManager.AuthenticationCallback(){
                @Override public void onAuthenticationError(int code,CharSequence error){
                    dialog.dismiss();done.accept(null);
                }
                @Override public void onAuthenticationSucceeded(FingerprintManager.AuthenticationResult result){
                    dialog.dismiss();done.accept(result.getCryptoObject().getCipher());
                }
            },null);
    }
    private static final class Modern {
        static void show(Activity a,Cipher cipher,CancellationSignal cancel,Consumer<Cipher> done){
            BiometricPrompt.Builder builder=new BiometricPrompt.Builder(a)
                .setTitle("SafeTie · Подтвердите личность")
                .setNegativeButton("Отмена",a.getMainExecutor(),(dialog,which)->done.accept(null));
            if(Build.VERSION.SDK_INT>=30)
                builder.setAllowedAuthenticators(android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG);
            builder.build().authenticate(new BiometricPrompt.CryptoObject(cipher),cancel,a.getMainExecutor(),
                new BiometricPrompt.AuthenticationCallback(){
                    @Override public void onAuthenticationError(int code,CharSequence error){done.accept(null);}
                    @Override public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result){
                        done.accept(result.getCryptoObject()==null?null:result.getCryptoObject().getCipher());
                    }
                });
        }
    }
}
