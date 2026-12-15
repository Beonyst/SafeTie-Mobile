package org.safetie.app;

import android.app.*;
import android.bluetooth.*;
import android.content.*;
import android.content.pm.PackageManager;
import android.graphics.*;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.os.*;
import android.text.*;
import android.view.*;
import android.widget.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.text.DateFormat;
import java.util.*;
import java.util.concurrent.*;
import org.json.*;

public final class MainActivity extends Activity {
    private static final int[] ACCENTS={0xff006859,0xff2856ad};
    private static final String[] ACCENT_NAMES={"Мятный","Синий"};
    private static final String SHORT_PASSWORD="Пароль должен содержать не менее 12 символов";
    private int INK,BG,MINT,WHITE,MUTED,accent;
    private static final int PICK=11,SAVE=12,CONNECT=13,CAMERA=15;
    private boolean dark,adding;
    private QrScanner scanner;
    private void applyColors(){
        dark=preferences().getBoolean("dark",false);
        accent=preferences().getInt("accent",ACCENTS[0]);
        boolean blue=accent==ACCENTS[1];
        TEAL=dark?(blue?0xffadcaff:0xff8ae5c5):accent;
        INK=dark?0xffe6f4f0:0xff163332;
        BG=dark?0xff101c1f:0xfff5f8f5;
        WHITE=dark?0xff1c2d30:Color.WHITE;
        MINT=dark?(blue?0xff293f63:0xff18483f):(blue?0xffdfeaff:0xffc8f6d8);
        MUTED=dark?0xffacc4c1:0xff546b68;
        root.setBackgroundColor(BG);
        getWindow().getDecorView().setSystemUiVisibility(dark?0:View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR);
        getWindow().setStatusBarColor(BG);
        getWindow().setNavigationBarColor(dark?BG:0xff163332);
    }
    private static final ExecutorService WORK=SyncService.WORK;
    private static final int ALERTS=16;
    private String pendingChat;
    private boolean resumed;
    private boolean started;
    // All launcher aliases share the original preview application's preferences.
    private SharedPreferences preferences(){
        return getSharedPreferences(MainActivity.class.getName(),MODE_PRIVATE);
    }
    private boolean background(){return preferences().getBoolean("background",true);}
    private LinearLayout root, body;
    private ScrollView scroll;
    private File db, qr;
    private JSONObject data;
    private String current;
    private final Map<String,String> drafts=new HashMap<>();
    private boolean busy, external;
    private int generation;
    private int TEAL;
    private Radio radio;
    private AlertDialog progress;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        db=new File(getNoBackupFilesDir(),"profile.redb");
        qr=new File(getCacheDir(),"card.png");
        root=column();applyColors();
        root.setOnApplyWindowInsetsListener((v,i)->{
            v.setPadding(i.getSystemWindowInsetLeft(),i.getSystemWindowInsetTop(),
                i.getSystemWindowInsetRight(),i.getSystemWindowInsetBottom());
            return i;
        });
        setContentView(root);
        if(state!=null)pendingChat=state.getString("pendingChat");
        else if((getIntent().getFlags()&Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY)==0)
            pendingChat=SyncService.target(getIntent());
        login();
    }
    @Override protected void onSaveInstanceState(Bundle out){
        super.onSaveInstanceState(out);
        out.putString("pendingChat",pendingChat);
    }
    @Override protected void onNewIntent(Intent intent){
        super.onNewIntent(intent);
        String target=SyncService.target(intent);
        if(target==null)return;
        pendingChat=target;
        if(data!=null)refresh();
    }
    private void unlocked(JSONObject snapshot){
        data=snapshot;
        if(!openPendingChat())contacts();
        startRadio();
    }
    // Consume only after authentication and a fresh snapshot, including new groups.
    private boolean openPendingChat(){
        if(pendingChat==null||data==null||busy)return false;
        String target=pendingChat;
        pendingChat=null;
        JSONArray list=data.optJSONArray("contacts");
        for(int i=0;i<list.length();i++){
            JSONObject card=list.optJSONObject(i);
            if(!target.equals(card.optString("id")))continue;
            adding=false;
            showingProfile=false;
            if(radio!=null)radio.cancelInvite();
            chat(card);
            return true;
        }
        SyncService.read(this,target);
        toast("Чат больше недоступен");
        contacts();
        return true;
    }
    boolean reading(String id){
        return resumed&&hasWindowFocus()&&data!=null&&id!=null&&id.equals(current)
            &&scroll.isLaidOut()&&!scroll.canScrollVertically(1);
    }
    private void readIfVisible(){
        if(reading(current))SyncService.read(this,current);
    }
    @Override public void onWindowFocusChanged(boolean focused){
        super.onWindowFocusChanged(focused);
        if(focused)readIfVisible();
    }
    private int dp(int n){return Math.round(n*getResources().getDisplayMetrics().density);}
    private LinearLayout column(){
        LinearLayout l=new LinearLayout(this);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }
    private LinearLayout row(LinearLayout parent){
        LinearLayout r=new LinearLayout(this);
        r.setGravity(Gravity.CENTER_VERTICAL);
        parent.addView(r,new LinearLayout.LayoutParams(-1,-2));
        return r;
    }
    private LinearLayout.LayoutParams weight(){return new LinearLayout.LayoutParams(0,-2,1);}
    private GradientDrawable box(int color,int radius){
        GradientDrawable d=new GradientDrawable();
        d.setColor(color);d.setCornerRadius(dp(radius));return d;
    }
    private TextView pageTitle;
    private ImageView chatPhoto;
    private String photoRevision="";
    private void addChatAvatar(JSONObject card){
        String name=card.optString("name").trim();
        FrameLayout badge=new FrameLayout(this);
        badge.setBackground(box(MINT,20));
        badge.setClipToOutline(true);
        TextView initial=new TextView(this);
        initial.setGravity(Gravity.CENTER);
        initial.setTextColor(TEAL);
        initial.setTextSize(18);
        initial.setText(name.isEmpty()?"?":name.substring(0,name.offsetByCodePoints(0,1)).toUpperCase(Locale.ROOT));
        badge.addView(initial,new FrameLayout.LayoutParams(-1,-1));
        chatPhoto=new ImageView(this);
        chatPhoto.setScaleType(ImageView.ScaleType.CENTER_CROP);
        badge.addView(chatPhoto,new FrameLayout.LayoutParams(-1,-1));
        badge.setContentDescription("Профиль · "+name);
        badge.setOnClickListener(v->details(card));
        LinearLayout bar=(LinearLayout)pageTitle.getParent();
        LinearLayout.LayoutParams size=new LinearLayout.LayoutParams(dp(40),dp(40));
        size.setMarginStart(dp(6));
        bar.addView(badge,bar.indexOfChild(pageTitle),size);
        refreshChatAvatar();
    }
    private void refreshChatAvatar(){
        final ImageView target=chatPhoto;
        final String id=current,known=photoRevision;
        final int epoch=generation;
        if(target==null||id==null)return;
        WORK.execute(()->{
            try{
                JSONObject result=Bridge.run("chatAvatar",id,known);
                if(!result.has("revision"))return;
                String encoded=result.optString("avatar");
                byte[] bytes=android.util.Base64.decode(encoded,android.util.Base64.DEFAULT);
                Bitmap photo=bytes.length==0?null:BitmapFactory.decodeByteArray(bytes,0,bytes.length);
                runOnUiThread(()->{
                    if(epoch!=generation||target!=chatPhoto||!id.equals(current))return;
                    photoRevision=result.optString("revision");
                    target.setImageBitmap(photo);
                    target.setBackgroundColor(photo==null?Color.TRANSPARENT:MINT);
                });
            }catch(Exception ignored){/* Keep the initial and retry on the next exchange. */}
        });
    }
    private static final int ATTACH=31,EXPORT_FILE=32,AVATAR=33;
    private String filePeer;
    private JSONObject exporting;
    private TextView text(LinearLayout p,String value,int size,int color){
        TextView t=new TextView(this);
        t.setText(value);t.setTextColor(color);t.setTextSize(size);t.setPadding(0,dp(5),0,dp(5));
        if(size>=20)t.setTypeface(Typeface.DEFAULT_BOLD);
        p.addView(t);return t;
    }
    private Button button(LinearLayout p,String title,boolean strong,Runnable action){
        Button b=new Button(this);
        b.setAllCaps(false);b.setText(title);b.setTextSize(15);
        b.setTextColor(strong?Color.WHITE:TEAL);b.setBackground(box(strong?accent:MINT,15));
        b.setPadding(dp(13),dp(10),dp(13),dp(10));b.setMinHeight(dp(48));b.setMinimumWidth(0);
        b.setOnClickListener(v->{if(!busy)action.run();});
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(p.getOrientation()==LinearLayout.VERTICAL?-1:-2,-2);
        params.setMargins(0,dp(6),0,dp(6));p.addView(b,params);return b;
    }
    private EditText input(LinearLayout p,String hint,boolean secret){
        EditText e=new EditText(this);
        e.setSingleLine(true);e.setSaveEnabled(false);
        e.setInputType(InputType.TYPE_CLASS_TEXT|(secret?InputType.TYPE_TEXT_VARIATION_PASSWORD:InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS));
        e.setTextSize(16);e.setTextColor(INK);e.setHintTextColor(MUTED);e.setHint(hint);
        e.setBackground(box(WHITE,13));e.setPadding(dp(15),dp(15),dp(15),dp(15));
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.setMargins(0,dp(6),0,dp(6));
        if(secret){
            LinearLayout field=row(p);
            field.setLayoutParams(lp);field.setBackground(box(WHITE,13));
            field.addView(e,weight());
            ImageButton eye=new ImageButton(this);
            eye.setBackground(box(WHITE,13));eye.setColorFilter(TEAL);
            eye.setImageResource(R.drawable.eye);
            eye.setContentDescription("Показать пароль");
            field.addView(eye,dp(48),dp(48));
            eye.setOnClickListener(v->{
                int start=e.getSelectionStart(),end=e.getSelectionEnd();
                boolean show=e.getTransformationMethod()!=null;
                e.setTransformationMethod(show?null:android.text.method.PasswordTransformationMethod.getInstance());
                if(start>=0&&end>=0)e.setSelection(start,end);
                eye.setImageResource(show?R.drawable.eye_off:R.drawable.eye);
                eye.setContentDescription(show?"Скрыть пароль":"Показать пароль");
            });
        }else p.addView(e,lp);
        return e;
    }
    private void startPage(String title,Runnable back){
        stopSearch();
        if(scanner!=null){scanner.close();scanner=null;}
        root.removeAllViews();
        LinearLayout top=row(root);top.setPadding(dp(14),dp(6),dp(14),dp(6));
        if(back!=null)button(top,"‹",false,back).setMinWidth(dp(46));
        TextView heading=text(top,"  "+title,22,INK);
        pageTitle=heading;
        chatPhoto=null;photoRevision="";
        heading.setLayoutParams(weight());heading.setSingleLine(true);heading.setEllipsize(TextUtils.TruncateAt.END);
        if(data!=null)button(top,"Закрыть",false,this::hideProfile);
        scroll=new ScrollView(this);
        root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        body=column();body.setPadding(dp(20),dp(8),dp(20),dp(20));
        scroll.addView(body);
    }
    private void toast(String msg){Toast.makeText(this,msg,Toast.LENGTH_LONG).show();}
    private interface Done{void accept(JSONObject v);}
    private void request(Callable<JSONObject> f,Done onSuccess,String failure){
        if(busy)return;
        busy=true;
        final int epoch=generation;
        WORK.execute(()->{
            JSONObject response=null;
            try{response=f.call();}catch(Exception ignored){}
            final JSONObject result=response;
            runOnUiThread(()->{
                if(epoch!=generation||isDestroyed())return;
                busy=false;
                if(progress!=null){progress.dismiss();progress=null;}

                if(result==null)toast(failure);else {onSuccess.accept(result);if(radio!=null&&data!=null)radio.update(data.optJSONArray("contacts"));}
            });
        });
    }
    private CancellationSignal biometric;
    private void authenticate(boolean enroll){
        if(busy||biometric!=null)return;
        getSystemService(android.view.inputmethod.InputMethodManager.class)
            .hideSoftInputFromWindow(root.getWindowToken(),0);
        CancellationSignal signal=new CancellationSignal();
        biometric=signal;
        busy=true;
        WORK.execute(()->{
            try{
                javax.crypto.Cipher cipher=BiometricLogin.prepare(this,enroll);
                runOnUiThread(()->{
                    if(signal!=biometric)return;
                    try{
                        BiometricLogin.prompt(this,cipher,signal,authenticated->{
                            if(signal!=biometric)return;
                            biometric=null;
                            busy=false;
                            if(authenticated!=cipher||!started){
                                toast("Биометрия не подтверждена. Доступен вход по паролю.");
                                return;
                            }
                            request(()->BiometricLogin.finish(this,db,enroll,authenticated),v->{
                                if(enroll)profileIfOpen();
                                else unlocked(v);
                            },"Биометрический ключ недоступен. Войдите по паролю и подключите биометрию заново.");
                        });
                    }catch(RuntimeException failure){biometricError(signal);}
                });
            }catch(Exception failure){runOnUiThread(()->biometricError(signal));}
        });
    }
    private void biometricError(CancellationSignal signal){
        if(signal!=biometric)return;
        biometric=null;
        busy=false;
        new AlertDialog.Builder(this).setTitle("Биометрия недоступна")
            .setMessage("Проверьте настройки телефона или войдите по паролю.")
            .setPositiveButton("ОК",null).show();
    }
    private void cancelBiometric(){
        CancellationSignal signal=biometric;
        biometric=null;
        if(signal!=null){busy=false;signal.cancel();}
    }
    private void login(){
        startPage("SafeTie",null);
        boolean fresh=!db.exists();
        LinearLayout cover=column();
        cover.setBackground(box(MINT,22));cover.setPadding(dp(22),dp(22),dp(22),dp(22));
        body.addView(cover,new LinearLayout.LayoutParams(-1,-2));
        ImageView logo=new ImageView(this);logo.setBackground(box(accent,14));
        logo.setImageDrawable(new android.graphics.drawable.Drawable(){
            final android.graphics.Paint paint=new android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG);
            public void draw(android.graphics.Canvas canvas){
                android.graphics.Rect bounds=getBounds();
                float w=bounds.width(),h=bounds.height();
                paint.setColor(Color.WHITE);
                paint.setStrokeWidth(w*.10f);
                canvas.drawLine(.32f*w,.59f*h,.68f*w,.41f*h,paint);
                canvas.drawCircle(.32f*w,.59f*h,.14f*w,paint);
                canvas.drawCircle(.68f*w,.41f*h,.14f*w,paint);
            }
            public void setAlpha(int alpha){paint.setAlpha(alpha);}
            public void setColorFilter(android.graphics.ColorFilter filter){paint.setColorFilter(filter);}
            public int getOpacity(){return android.graphics.PixelFormat.TRANSLUCENT;}
        });
        cover.addView(logo,dp(52),dp(52));
        text(cover,"На связи без интернета",23,TEAL);
        text(cover,"Личный профиль и переписка хранятся на телефоне.",15,INK);
        text(body,fresh?"Создать профиль":"Открыть профиль",23,INK);
        EditText name=fresh?input(body,"Ваше имя",false):null;
        EditText pass=input(body,"Пароль",true);
        EditText confirm=fresh?input(body,"Повторите пароль",true):null;
        if(fresh)text(body,"Не менее 12 символов. Восстановления пароля нет.",14,MUTED);
        button(body,fresh?"Создать профиль":"Войти",true,()->{
            String n=fresh?name.getText().toString().trim():"",pw=pass.getText().toString();
            boolean shortPassword=pw.codePointCount(0,pw.length())<12;
            // Existing profiles may have a shorter password under the previous UTF-8 limit.
            if(shortPassword&&(fresh||pw.getBytes(StandardCharsets.UTF_8).length<12)){toast(SHORT_PASSWORD);return;}
            if(fresh&&!pw.contentEquals(confirm.getText())){toast("Пароли не совпадают");return;}
            if(fresh&&(n.isEmpty()||n.getBytes(StandardCharsets.UTF_8).length>64||n.chars().anyMatch(Character::isISOControl))){toast("Введите имя длиной до 64 байтов");return;}
            pass.setText("");if(fresh)confirm.setText("");
            request(()->Bridge.run("unlock",db.getPath(),pw,n,null),this::unlocked,
                shortPassword?SHORT_PASSWORD:"Не удалось открыть профиль. Проверьте пароль.");
        });
        if(!fresh&&BiometricLogin.enabled(this))
            button(body,"Войти по биометрии",false,()->authenticate(false));
    }
    private void contacts(){
        adding=false;showingProfile=false;if(radio!=null)radio.cancelInvite();current=null;startPage("SafeTie",null);
        text(body,data.optJSONObject("me").optString("name"),22,INK);
        navigation(0);
        text(body,"Диалоги",22,INK);
        button(body,"+ Создать чат",false,this::createGroup);
        JSONArray list=data.optJSONArray("contacts");
        if(list.length()==0){
            text(body,"Познакомьтесь лично",19,TEAL);
            text(body,"Покажите свой QR и выберите изображение карточки собеседника. Сравните отпечатки на обоих устройствах.",16,MUTED);
        }
        for(int i=0;i<list.length();i++){
            JSONObject c=list.optJSONObject(i);
            String id=c.optString("id");
            String preview="Начните диалог";
            JSONArray history=data.optJSONArray("history");
            for(int j=history.length()-1;j>=0;j--){
                JSONObject m=history.optJSONObject(j);
                if(id.equals(m.optString("id"))){preview=(m.optBoolean("out")?"Вы: ":"")+m.optString("text");break;}
            }
            LinearLayout item=column();item.setPadding(dp(16),dp(9),dp(16),dp(9));item.setBackground(box(WHITE,16));
            text(item,(c.has("members")?"Чат · ":"")+c.optString("name"),19,INK).setTypeface(Typeface.DEFAULT_BOLD);
            TextView subtitle=text(item,preview,15,MUTED);subtitle.setMaxLines(1);subtitle.setEllipsize(TextUtils.TruncateAt.END);
            LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.bottomMargin=dp(8);body.addView(item,lp);
            item.setOnClickListener(v->{if(!busy)chat(c);});
        }
    }
    private void createGroup(){
        adding=true;current=null;
        startPage("Создать чат",this::contacts);
        EditText title=input(body,"Название чата",false);
        text(body,"Выберите от 2 до 5 контактов. Для ответов всем участникам нужно добавить друг друга.",15,MUTED);
        TextView error=text(body,"Введите название (до 80 символов) и выберите от 2 до 5 контактов.",
            16,dark?0xffffa69f:0xffad2828);
        error.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        error.setVisibility(View.GONE);
        Set<String> selected=new LinkedHashSet<>();
        JSONArray list=data.optJSONArray("contacts");
        for(int i=0;i<list.length();i++){
            JSONObject card=list.optJSONObject(i);
            if(card.has("members"))continue;
            CheckBox check=new CheckBox(this);
            check.setText(card.optString("name"));check.setTextColor(INK);check.setMinHeight(dp(48));
            check.setOnCheckedChangeListener((btn,on)->{
                if(on&&selected.size()>=5){btn.setChecked(false);toast("Максимум 5 контактов");return;}
                if(on)selected.add(card.optString("id"));else selected.remove(card.optString("id"));
            });
            body.addView(check,-1,-2);
        }
        button(body,"Создать чат",true,()->{
            String name=title.getText().toString().trim();
            if(selected.size()<2||name.isEmpty()||name.codePointCount(0,name.length())>80||name.chars().anyMatch(Character::isISOControl)){
                error.setVisibility(View.VISIBLE);
                error.post(()->error.requestRectangleOnScreen(new Rect(0,0,error.getWidth(),error.getHeight())));
                return;
            }
            String ids=TextUtils.join(",",selected);
            request(()->Bridge.run("group",name,ids),v->{data=v;contacts();},"Не удалось создать чат");
        });
    }
    private String fingerprint(JSONObject card){return card.optString("print").replaceAll("(.{8})(?!$)","$1 ");}
    private void myCode(){
        request(()->Bridge.run("qr",qr.getPath(),"").put("code",Bridge.run("invite","","").getString("code")),v->{
            startPage("Мой QR",this::contacts);
            text(body,"Этот код нужно показывать при личной встрече",16,INK);
            String secret=v.optString("code");
            TextView token=text(body,secret.replaceAll("(.{4})(?!$)","$1 "),19,TEAL);
            token.setTypeface(Typeface.MONOSPACE);
            text(body,"Приём открыт на 2 минуты. Разрешите обнаружение и держите этот экран открытым.",14,MUTED);
            startRadio();
            if(radio!=null&&adapter().isEnabled()){
                radio.invite(secret);
                token.postDelayed(()->token.setText("Код истёк"),120000);
                external=true;
                startActivityForResult(new Intent(BluetoothAdapter.ACTION_REQUEST_DISCOVERABLE).putExtra(BluetoothAdapter.EXTRA_DISCOVERABLE_DURATION,120),14);
            }else token.setText("Включите Bluetooth и откройте код заново");
            ImageView image=new ImageView(this);image.setAdjustViewBounds(true);
            image.setImageBitmap(BitmapFactory.decodeFile(qr.getPath()));body.addView(image,-1,-2);
            text(body,v.optString("name"),20,INK);
            text(body,fingerprint(v),15,TEAL).setTypeface(Typeface.MONOSPACE);
            text(body,"Показывайте код только при личной встрече.",15,MUTED);
            button(body,"Сохранить QR в PNG",true,()->{
                external=true;
                startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).setType("image/png")
                    .addCategory(Intent.CATEGORY_OPENABLE).putExtra(Intent.EXTRA_TITLE,"SafeTie.png"),SAVE);
            });
        },"Не удалось создать QR");
    }
    private void pick(){
        external=true;
        startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*")
            .addCategory(Intent.CATEGORY_OPENABLE),PICK);
    }
    private JSONObject scan(Uri uri)throws Exception{
        File file=new File(getCacheDir(),"incoming.png");
        try{
            try(InputStream in=getContentResolver().openInputStream(uri);
                OutputStream out=new FileOutputStream(file)){
                byte[] buf=new byte[16384];int total=0,n;
                while((n=in.read(buf))!=-1){total+=n;if(total>16777216)throw new IOException();out.write(buf,0,n);}
            }
            BitmapFactory.Options bounds=new BitmapFactory.Options();bounds.inJustDecodeBounds=true;
            BitmapFactory.decodeFile(file.getPath(),bounds);
            if(bounds.outWidth<=0||bounds.outHeight<=0||bounds.outWidth>4096||bounds.outHeight>4096)throw new IOException();
            if(!"image/png".equals(bounds.outMimeType)){
                Bitmap photo=BitmapFactory.decodeFile(file.getPath());
                try(OutputStream out=new FileOutputStream(file)){if(!photo.compress(Bitmap.CompressFormat.PNG,100,out))throw new IOException();}
                finally{photo.recycle();}
            }
            return Bridge.run("scan",file.getPath(),"");
        }finally{file.delete();}
    }
    @Override protected void onActivityResult(int requestCode,int status,Intent intent){
        super.onActivityResult(requestCode,status,intent);
        external=false;
        if(data==null||status!=RESULT_OK||intent==null||intent.getData()==null)return;
        Uri uri=intent.getData();
        if(requestCode==AVATAR){
            if(showingProfile && bioField!=null)saveProfile("replace",uri);
            return;
        }
        if(requestCode==ATTACH){
            String peer=filePeer;
            if(peer==null||!peer.equals(current))return;
            String name="attachment.bin";
            try(android.database.Cursor cursor=getContentResolver().query(uri,new String[]{android.provider.OpenableColumns.DISPLAY_NAME},null,null,null)){
                if(cursor!=null&&cursor.moveToFirst()&&!cursor.isNull(0))name=cursor.getString(0);
            }catch(RuntimeException ignored){}
            final String filename=name;
            new AlertDialog.Builder(this).setTitle("Отправить файл?").setMessage(filename+" · до 1 МиБ")
                .setNegativeButton("Отмена",null).setPositiveButton("Отправить",(d,i)->{
                    if(data==null||!peer.equals(current))return;
                    request(()->{
                        try(InputStream in=getContentResolver().openInputStream(uri);ByteArrayOutputStream out=new ByteArrayOutputStream()){
                            byte[] buffer=new byte[8192];int n;
                            while((n=in.read(buffer))!=-1){
                                if(out.size()+n>1048576)throw new IOException();
                                out.write(buffer,0,n);
                            }
                            return Bridge.run("file",peer,filename,android.util.Base64.encodeToString(out.toByteArray(),android.util.Base64.NO_WRAP),null);
                        }
                    },v->{data=v;refreshAfterFile(peer);},"Не удалось отправить файл. Проверьте размер, очередь и контакты.");
                }).show();
        }else if(requestCode==EXPORT_FILE && exporting!=null){
            JSONObject file=exporting;exporting=null;
            request(()->{
                try(OutputStream out=getContentResolver().openOutputStream(uri,"wt")){
                    out.write(android.util.Base64.decode(file.getString("bytes"),android.util.Base64.DEFAULT));
                }
                return new JSONObject();
            },v->toast("Файл сохранён"),"Ошибка сохранения");
        }else if(requestCode==SAVE){
            request(()->{
                try(InputStream in=new FileInputStream(qr);OutputStream out=getContentResolver().openOutputStream(uri)){
                    byte[] buf=new byte[8192];int n;while((n=in.read(buf))!=-1)out.write(buf,0,n);
                }
                return new JSONObject();
            },v->toast("QR сохранён"),"Ошибка записи");
        }else if(requestCode==PICK){
            request(()->scan(uri),this::confirmCard,"Не удалось распознать код. Используйте PNG или чёткий снимок одного QR до 4096 × 4096.");
        }
    }
    private void refreshAfterFile(String id){
        JSONArray list=data.optJSONArray("contacts");
        for(int i=0;i<list.length();i++){
            JSONObject c=list.optJSONObject(i);
            if(id.equals(c.optString("id"))){updateMessages(c,true,-1);return;}
        }
        contacts();
    }
    private AlertDialog contactDetails;
    private void details(JSONObject card){
        if(card.has("members"))showDetails(card,null);
        else{
            String id=card.optString("id");
            request(()->Bridge.run("contactProfile",id,""),v->{
                if(id.equals(current))showDetails(card,v);
            },"Не удалось открыть карточку контакта");
        }
    }
    private void showDetails(JSONObject card,JSONObject profile){
        AlertDialog.Builder dialog=new AlertDialog.Builder(this).setTitle(card.optString("name")).setNegativeButton("Назад",null);
        if(card.has("members")){
            JSONArray people=card.optJSONArray("members");
            StringBuilder names=new StringBuilder("Участники");
            for(int i=0;i<people.length();i++)names.append("\n").append(people.optString(i));
            dialog.setMessage(names);
        }else{
            String id=card.optString("id");
            ScrollView viewport=new ScrollView(this);
            LinearLayout panel=column();
            panel.setBackgroundColor(WHITE);
            panel.setPadding(dp(22),dp(12),dp(22),dp(12));
            viewport.addView(panel);
            String encoded=profile.optString("avatar"),bio=profile.optString("bio");
            if(!encoded.isEmpty()){
                byte[] png=android.util.Base64.decode(encoded,android.util.Base64.DEFAULT);
                ImageView avatar=new ImageView(this);
                avatar.setImageBitmap(BitmapFactory.decodeByteArray(png,0,png.length));
                avatar.setContentDescription("Аватар контакта");
                panel.addView(avatar,new LinearLayout.LayoutParams(-1,dp(176)));
            }
            if(!bio.isEmpty()){
                text(panel,"О себе",14,TEAL);
                text(panel,bio,17,INK);
            }else if(encoded.isEmpty()){
                text(panel,"Профиль пока недоступен. Данные появятся после обмена, если контакт открыл к ним доступ.",15,MUTED);
            }
            text(panel,"Отпечаток контакта",14,TEAL);
            text(panel,fingerprint(card),14,INK).setTypeface(Typeface.MONOSPACE);
            text(panel,"Удаление контакта не отзывает уже переданные письма.",14,MUTED);
            dialog.setView(viewport)
                .setPositiveButton("Удалить контакт",(d,i)->{
                    if(data!=null)request(()->Bridge.run("remove",id,""),v->{drafts.remove(id);data=v;contacts();},"Ошибка удаления");
                });
        }
        contactDetails=dialog.show();
    }
    private void chat(JSONObject card){
        current=card.optString("id");
        String id=current;
        startPage(card.optString("name"),this::contacts);
        scroll.setOnScrollChangeListener((view,x,y,oldX,oldY)->{
            if(view==scroll&&y>oldY)readIfVisible();
        });
        if(!card.has("members"))addChatAvatar(card);
        pageTitle.setTextColor(TEAL);
        pageTitle.setOnClickListener(v->details(card));
        text(body,"Автообмен по Bluetooth  ·  7 дней",14,MUTED);
        updateMessages(card,true,-1);
        LinearLayout bar=row(root);bar.setPadding(dp(12),dp(6),dp(12),dp(10));
        Button attach=button(bar,"+",false,()->{
            external=true;filePeer=id;
            startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE),ATTACH);
        });
        attach.setContentDescription("Прикрепить файл до 1 МиБ");
        attach.setPadding(0,dp(8),0,dp(8));
        attach.setMinWidth(dp(38));
        attach.setLayoutParams(new LinearLayout.LayoutParams(dp(38),-2));
        EditText draft=input(bar,"Сообщение",false);
        draft.setLayoutParams(weight());draft.setText(drafts.getOrDefault(id,""));
        draft.addTextChangedListener(new TextWatcher(){
            public void beforeTextChanged(CharSequence s,int start,int count,int after){}
            public void onTextChanged(CharSequence s,int start,int before,int count){drafts.put(id,s.toString());}
            public void afterTextChanged(Editable s){}
        });
        button(bar,"Отправить",true,()->{
            String msg=draft.getText().toString().trim();
            if(msg.isEmpty())return;
            if(msg.getBytes(StandardCharsets.UTF_8).length>4096){toast("Максимум 4096 байтов");return;}
            JSONObject base=data;
            String submitted=draft.getText().toString();
            request(()->Bridge.update(base,id,msg),v->{
                if(submitted.equals(draft.getText().toString()))draft.setText("");
                data=v;
                updateMessages(card,true,v.optInt("appendFrom",-1));
            },"Не удалось сохранить сообщение");
        });
    }
    private static final String[] EMOJI={"🔥","❤️","😱","🤯","💔"};
    private AlertDialog reactions;
    private void chooseReaction(JSONObject card,JSONObject message){
        String peer=message.optString("id"),post=message.optString("post");
        int mine=message.optInt("mine");
        String[] names={"Огонёк","Сердце","Испуг","Взрыв головы","Разбитое сердце"};
        String[] choices=new String[EMOJI.length];
        for(int i=0;i<choices.length;i++)
            choices[i]=EMOJI[i]+"   "+names[i]+(((mine>>i)&1)!=0?"   ✓":"");
        reactions=new AlertDialog.Builder(this).setTitle("Реакции · до двух")
            .setItems(choices,(dialog,index)->{
                if(!peer.equals(current)||data==null)return;
                if(Integer.bitCount(mine)>=2&&(mine&(1<<index))==0){
                    toast("Сначала снимите одну из двух реакций");return;
                }
                JSONObject base=data;
                request(()->{
                    Bridge.run("react",peer,post,Integer.toString(index),null);
                    return Bridge.update(base,null,null);
                },v->{
                    data=v;
                    if(peer.equals(current))updateMessages(card,false,-1);
                },"Не удалось отправить реакцию");
            }).setNegativeButton("Отмена",null).show();
    }
    private LinearLayout bubble(JSONObject card,JSONObject m,DateFormat fmt){
        boolean out=m.optBoolean("out");
        LinearLayout bubble=column();bubble.setBackground(box(out?MINT:WHITE,16));
        bubble.setPadding(dp(13),dp(6),dp(13),dp(6));
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-2,-2);
        lp.setMargins(out?dp(42):0,dp(6),out?0:dp(42),0);lp.gravity=out?Gravity.END:Gravity.START;
        bubble.setLayoutParams(lp);
        bubble.setTag(m.optString("revision"));
        if(!out&&card.has("members"))text(bubble,m.optString("author"),14,TEAL);
        text(bubble,m.optString("text"),17,INK);
        if(m.has("file"))button(bubble,"Сохранить файл",false,()->{
            exporting=m;external=true;
            startActivityForResult(new Intent(Intent.ACTION_CREATE_DOCUMENT).setType("application/octet-stream")
                .addCategory(Intent.CATEGORY_OPENABLE).putExtra(Intent.EXTRA_TITLE,m.optString("file")),EXPORT_FILE);
        });
        text(bubble,(out?m.optString("status")+" · ":"")+fmt.format(new Date(m.optLong("time"))),12,MUTED);
        if(!m.isNull("post")){
            JSONArray counts=m.optJSONArray("counts");
            StringBuilder summary=new StringBuilder();
            for(int i=0;i<EMOJI.length;i++){
                int count=counts.optInt(i);
                if(count>0)summary.append(EMOJI[i]).append(" ").append(count).append("   ");
            }
            if(summary.length()>0)text(bubble,summary.toString().trim(),16,TEAL);
            bubble.setOnLongClickListener(view->{chooseReaction(card,m);return true;});
        }
        return bubble;
    }
    private void updateMessages(JSONObject card,boolean follow,int appendFrom){
        ScrollView viewport=scroll;
        LinearLayout content=body;
        boolean bottom=follow||!viewport.canScrollVertically(1);
        // Child zero is the caption. Preserve duplicate posts with identical revisions.
        Map<String,ArrayDeque<View>> existing=new HashMap<>();
        int firstChild=appendFrom<0?1:content.getChildCount();
        for(int i=firstChild;i<content.getChildCount();i++){
            View child=content.getChildAt(i);
            existing.computeIfAbsent((String)child.getTag(),k->new ArrayDeque<>()).add(child);
        }
        JSONArray history=data.optJSONArray("history");
        DateFormat fmt=DateFormat.getDateTimeInstance(DateFormat.SHORT,DateFormat.SHORT);
        List<View> ordered=new ArrayList<>();
        View anchor=null;
        for(int i=Math.max(0,appendFrom);i<history.length();i++){
            JSONObject m=history.optJSONObject(i);
            if(!current.equals(m.optString("id")))continue;
            ArrayDeque<View> matches=existing.get(m.optString("revision"));
            View view=matches==null?null:matches.poll();
            if(view==null)view=bubble(card,m,fmt);
            else if(anchor==null&&view.getBottom()>viewport.getScrollY())anchor=view;
            ordered.add(view);
        }
        boolean changed=false;
        for(ArrayDeque<View> unused:existing.values()){
            for(View view:unused){content.removeView(view);changed=true;}
        }
        for(int i=0;i<ordered.size();i++){
            View view=ordered.get(i);
            if(content.getChildAt(firstChild+i)==view)continue;
            if(view.getParent()!=null)content.removeView(view);
            content.addView(view,firstChild+i);
            changed=true;
        }
        if(!changed)return;
        final View retained=anchor;
        int offset=anchor==null?0:anchor.getTop()-viewport.getScrollY();
        viewport.getViewTreeObserver().addOnPreDrawListener(new ViewTreeObserver.OnPreDrawListener(){
            public boolean onPreDraw(){
                viewport.getViewTreeObserver().removeOnPreDrawListener(this);
                if(viewport==scroll){
                    if(bottom)viewport.scrollTo(0,content.getHeight());
                    else if(retained!=null&&retained.getParent()==content)
                        viewport.scrollTo(0,retained.getTop()-offset);
                    readIfVisible();
                }
                return true;
            }
        });
    }
    private void theme(boolean night){
        preferences().edit().putBoolean("dark",night).apply();applyColors();profile();
    }
    private String lockInfo(boolean on){
        return on?"При возвращении потребуется пароль.":"Профиль останется открытым, пока Android сохраняет приложение в памяти.";
    }
    private CheckBox shareProfile;
    private EditText bioField;
    private JSONObject personal;
    private void saveProfile(String mode,Uri uri){
        String action=(shareProfile.isChecked()?"share:":"private:")+mode;
        String bio=bioField.getText().toString().trim();
        if(bio.codePointCount(0,bio.length())>160){toast("Максимум 160 символов");return;}
        request(()->{
            String encoded="";
            if(uri!=null){
                try(InputStream in=getContentResolver().openInputStream(uri);
                    ByteArrayOutputStream out=new ByteArrayOutputStream()){
                    byte[] buffer=new byte[8192];int n;
                    while((n=in.read(buffer))!=-1){
                        if(out.size()+n>8*1024*1024)throw new IOException();
                        out.write(buffer,0,n);
                    }
                    if(out.size()==0)throw new IOException();
                    encoded=android.util.Base64.encodeToString(out.toByteArray(),android.util.Base64.NO_WRAP);
                }
            }
            return Bridge.run("saveProfile",bio,action,encoded,null);
        },v->{personal=v;profileIfOpen();toast("Профиль сохранён");},"Не удалось сохранить профиль. Выберите JPEG или PNG до 8 МиБ");
    }
    private void personalPanel(){
        LinearLayout box=panel();
        text(box,"О себе",16,TEAL);
        String encoded=personal.optString("avatar");
        if(!encoded.isEmpty()){
            byte[] bytes=android.util.Base64.decode(encoded,android.util.Base64.DEFAULT);
            ImageView photo=new ImageView(this);
            photo.setImageBitmap(BitmapFactory.decodeByteArray(bytes,0,bytes.length));
            photo.setContentDescription("Мой аватар");
            box.addView(photo,new LinearLayout.LayoutParams(dp(96),dp(96)));
        }
        bioField=input(box,"Описание до 160 символов",false);
        bioField.setText(personal.optString("bio"));
        shareProfile=new CheckBox(this);
        shareProfile.setText("Показывать аватар и описание моим контактам");
        shareProfile.setTextColor(INK);
        shareProfile.setChecked(personal.optBoolean("shared"));
        box.addView(shareProfile);
        text(box,"Изменения видны после следующего прямого обмена по Bluetooth.",14,MUTED);
        button(box,"Сохранить профиль",true,()->saveProfile("keep",null));
        button(box,"Выбрать аватар и сохранить",false,()->{
            external=true;
            startActivityForResult(new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*")
                .putExtra(Intent.EXTRA_MIME_TYPES,new String[]{"image/png","image/jpeg"})
                .addCategory(Intent.CATEGORY_OPENABLE),AVATAR);
        });
        if(!encoded.isEmpty())button(box,"Убрать аватар",false,()->saveProfile("clear",null));
    }
    private boolean showingProfile;
    private void profileIfOpen(){if(data!=null&&showingProfile)profile();}
    private void profile(){
        adding=false;showingProfile=true;
        startPage("Профиль",null);
        navigation(2);
        JSONObject me=data.optJSONObject("me");
        text(body,me.optString("name"),26,INK);
        text(body,fingerprint(me),14,MUTED).setTypeface(Typeface.MONOSPACE);
        if(personal!=null)personalPanel();
        else request(()->Bridge.run("profile","",""),v->{personal=v;profileIfOpen();},"Не удалось загрузить профиль");
        button(body,"Мой QR и код встречи",true,this::myCode);
        LinearLayout appearance=panel();
        text(appearance,"Оформление",20,INK);
        LinearLayout themes=row(appearance);
        tab(themes,"Светлая",!dark,()->theme(false));
        tab(themes,"Тёмная",dark,()->theme(true));
        int chosen=0;
        for(int i=0;i<ACCENTS.length;i++)if(ACCENTS[i]==accent)chosen=i;
        final int selected=chosen;
        button(appearance,"Акцент · "+ACCENT_NAMES[selected],false,()->new AlertDialog.Builder(this)
            .setTitle("Цвет акцента")
            .setSingleChoiceItems(ACCENT_NAMES,selected,(dialog,index)->{
                dialog.dismiss();
                if(index==selected)return;
                preferences().edit().putInt("accent",ACCENTS[index]).apply();
                applyColors();profile();
                toast("Цветовая схема обновится после перезапуска приложения");
            }).setNegativeButton("Отмена",null).show());
        text(appearance,"Значок приложения",16,INK);
        LinearLayout icons=row(appearance);
        boolean blueIcon=blueIcon();
        tab(icons,"Мятный",!blueIcon,()->setIcon(false));
        tab(icons,"Синий",blueIcon,()->setIcon(true));
        LinearLayout privacy=panel();
        Switch toggle=new Switch(this);
        toggle.setText("Блокировать при сворачивании");
        toggle.setTextSize(16);toggle.setTextColor(INK);toggle.setMinHeight(dp(48));
        toggle.setChecked(preferences().getBoolean("lockOnStop",true));
        privacy.addView(toggle,-1,-2);
        TextView explanation=text(privacy,lockInfo(toggle.isChecked()),14,MUTED);
        toggle.setOnCheckedChangeListener((b,on)->{
            preferences().edit().putBoolean("lockOnStop",on).apply();
            explanation.setText(lockInfo(on));
        });
        boolean enrolled=BiometricLogin.enabled(this);
        button(privacy,enrolled?"Отключить биометрию":"Включить вход по биометрии",false,()->{
            if(!enrolled){authenticate(true);return;}
            request(()->{BiometricLogin.forget(this);return new JSONObject();},
                v->profileIfOpen(),"Не удалось отключить биометрию");
        });
        text(privacy,"Отпечаток пальца или защищённое распознавание лица. Пароль остаётся доступен.",14,MUTED);
        LinearLayout sync=panel();
        Switch backgroundSwitch=new Switch(this);
        backgroundSwitch.setText("Фоновый обмен по Bluetooth");
        backgroundSwitch.setTextSize(16);backgroundSwitch.setTextColor(INK);
        backgroundSwitch.setMinHeight(dp(48));backgroundSwitch.setChecked(background());
        sync.addView(backgroundSwitch,-1,-2);
        text(sync,"После закрытия окна сообщения продолжат приходить и отправляться. При автоблокировке служба сохраняет доступ к переписке. Для полной остановки выйдите из профиля.",15,MUTED);
        backgroundSwitch.setOnCheckedChangeListener((b,on)->{
            preferences().edit().putBoolean("background",on).apply();
            if(on)startRadio();else{
                ResumeReceiver.forget(this);
                SyncService.background(this,false);
            }
            profile();
        });
        if(background()){
            Switch resume=new Switch(this);
            resume.setText("Восстанавливать обмен после перезапуска");
            resume.setTextSize(16);resume.setTextColor(INK);resume.setMinHeight(dp(48));
            resume.setChecked(ResumeReceiver.enabled(this));sync.addView(resume,-1,-2);
            text(sync,"Телефон сможет открыть хранилище для обмена без ввода пароля после перезапуска процесса или телефона. Ключ защищён Android Keystore. Для входа нужен пароль или подключённая биометрия.",14,MUTED);
            resume.setOnCheckedChangeListener((btn,on)->{
                if(busy){profile();return;}
                if(!on){
                    ResumeReceiver.forget(this);
                    SyncService.background(this,false);
                    startRadio();
                    return;
                }
                btn.setEnabled(false);
                request(()->{
                    try{ResumeReceiver.enable(this);return new JSONObject();}
                    catch(Exception failure){runOnUiThread(this::profileIfOpen);throw failure;}
                },v->{
                    SyncService.background(this,false);startRadio();profileIfOpen();
                },"Не удалось включить восстановление обмена");
            });
        }
        button(sync,"Настроить уведомления",false,()->{
            Intent settings=new Intent(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS)
                .putExtra(android.provider.Settings.EXTRA_APP_PACKAGE,getPackageName());
            startActivity(settings);
        });
        button(body,"Выйти из профиля",false,this::lock);
        button(body,"Удалить профиль",false,()->new AlertDialog.Builder(this)
            .setTitle("Удалить профиль с телефона?")
            .setMessage("Будут удалены ключи, контакты, история и очередь. Восстановление невозможно. Сохранённые отдельно PNG останутся.")
            .setNegativeButton("Отмена",null).setPositiveButton("Удалить навсегда",(d,i)->{
                ResumeReceiver.forget(this);clear();root.removeAllViews();
                WORK.execute(()->{
                    try{BiometricLogin.forget(this);}catch(Exception ignored){}
                    boolean ok=!db.exists()||db.delete();
                    if(ok)preferences().edit().clear().apply();
                    runOnUiThread(()->{if(!ok)toast("Не удалось удалить профиль");applyColors();login();});
                });
            }).show()).setTextColor(dark?0xffffa69f:0xffad2828);
    }
    private ComponentName icon(boolean blue){
        return new ComponentName(this,"org.safetie.app."+(blue?"Blue":"Mint"));
    }
    private boolean blueIcon(){
        return getPackageManager().getComponentEnabledSetting(icon(true))==PackageManager.COMPONENT_ENABLED_STATE_ENABLED;
    }
    private void setIcon(boolean blue){
        if(blue==blueIcon())return;
        PackageManager pm=getPackageManager();
        try{
            pm.setComponentEnabledSetting(icon(blue),PackageManager.COMPONENT_ENABLED_STATE_ENABLED,PackageManager.DONT_KILL_APP);
            pm.setComponentEnabledSetting(icon(!blue),PackageManager.COMPONENT_ENABLED_STATE_DISABLED,PackageManager.DONT_KILL_APP);
            profile();
            toast("Значок на рабочем столе обновится через несколько секунд.");
        }catch(RuntimeException e){toast("Не удалось изменить значок");}
    }
    private boolean permitted(){
        if(Build.VERSION.SDK_INT>=31)return checkSelfPermission("android.permission.BLUETOOTH_CONNECT")==0&&checkSelfPermission("android.permission.BLUETOOTH_SCAN")==0&&checkSelfPermission("android.permission.BLUETOOTH_ADVERTISE")==0;
        return checkSelfPermission("android.permission.ACCESS_FINE_LOCATION")==0;
    }
    private BluetoothAdapter adapter(){
        BluetoothManager m=getSystemService(BluetoothManager.class);return m==null?null:m.getAdapter();
    }
    private void startRadio(){
        if(data==null||!started)return;
        if(!permitted()){
            requestPermissions(Build.VERSION.SDK_INT>=31?new String[]{"android.permission.BLUETOOTH_CONNECT","android.permission.BLUETOOTH_SCAN","android.permission.BLUETOOTH_ADVERTISE"}:new String[]{"android.permission.ACCESS_FINE_LOCATION"},CONNECT);
            return;
        }
        BluetoothAdapter a=adapter();
        if(a==null){toast("Bluetooth недоступен");return;}
        radio=SyncService.connect(this,a,data.optJSONArray("contacts"));
        SyncService.background(this,background());
        if(Build.VERSION.SDK_INT>=33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS")!=PackageManager.PERMISSION_GRANTED
            && !preferences().getBoolean("askedAlerts",false)){
            preferences().edit().putBoolean("askedAlerts",true).apply();
            requestPermissions(new String[]{"android.permission.POST_NOTIFICATIONS"},ALERTS);
        }
    }
    void refresh(){
        if(data==null)return;
        if(busy){root.postDelayed(this::refresh,500);return;}
        JSONObject base=data;
        int epoch=generation;
        WORK.execute(()->{
            try{
                JSONObject v=Bridge.update(base,null,null);
                runOnUiThread(()->{
                    if(epoch!=generation||data==null)return;
                    if(busy){root.postDelayed(this::refresh,500);return;}
                    if(data!=base){refresh();return;}
                    refreshChatAvatar();
                    if(v==base){openPendingChat();return;}
                    boolean joined=v.optJSONArray("contacts").length()>data.optJSONArray("contacts").length();
                    data=v;if(radio!=null)radio.update(v.optJSONArray("contacts"));
                    if(openPendingChat())return;
                    if(current==null&&joined){toast("Контакт добавлен");contacts();return;}
                    if(current!=null){
                        JSONArray list=data.optJSONArray("contacts");
                        for(int i=0;i<list.length();i++)if(current.equals(list.optJSONObject(i).optString("id"))){updateMessages(list.optJSONObject(i),false,v.optInt("appendFrom",-1));return;}
                        contacts();
                    }else if(!showingProfile&&!adding)contacts();
                });
            }catch(Exception ignored){}
        });
    }
    private void tab(LinearLayout bar,String title,boolean selected,Runnable callback){
        Button b=button(bar,title,selected,callback);
        LinearLayout.LayoutParams lp=weight();
        lp.setMargins(dp(2),dp(4),dp(2),dp(4));
        b.setLayoutParams(lp);
        b.setTextSize(14);
        b.setPadding(dp(3),dp(10),dp(3),dp(10));
        b.setSelected(selected);
    }
    private void navigation(int selected){
        LinearLayout bar=row(root);
        bar.setPadding(dp(8),dp(6),dp(8),dp(6));
        bar.setBackgroundColor(WHITE);
        tab(bar,"Диалоги",selected==0,this::contacts);
        tab(bar,"Добавить",selected==1,this::addContact);
        tab(bar,"Профиль",selected==2,this::profile);
    }
    private LinearLayout panel(){
        LinearLayout card=column();
        card.setBackground(box(WHITE,18));
        card.setPadding(dp(16),dp(12),dp(16),dp(14));
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);
        lp.bottomMargin=dp(14);
        body.addView(card,lp);
        return card;
    }
    private void addContact(){
        adding=true;
        showingProfile=false;
        current=null;
        if(radio!=null)radio.cancelInvite();
        startPage("Добавить контакт",null);
        navigation(1);
        LinearLayout camera=panel();
        text(camera,"QR-код собеседника",20,INK);
        text(camera,"Попросите собеседника открыть свой QR в профиле. Сверьте имя и отпечаток при встрече.",15,MUTED);
        button(camera,"Сканировать камерой",true,this::camera);
        button(camera,"Выбрать изображение",false,this::pick);
        LinearLayout manual=panel();
        text(manual,"Код встречи",20,INK);
        text(manual,"Введите 24 символа с экрана собеседника.",15,MUTED);
        EditText code=input(manual,"0000 0000 0000 0000 0000 0000",false);
        code.setBackground(box(BG,12));
        code.setTypeface(Typeface.MONOSPACE);
        code.setTextSize(14);
        code.setFilters(new InputFilter[]{new InputFilter.AllCaps(),new InputFilter.LengthFilter(32)});
        button(manual,"Найти телефон рядом",true,()->{
            String secret=code.getText().toString().replaceAll("[- ]","").toUpperCase(Locale.ROOT);
            if(!secret.matches("[0-9A-F]{24}")){code.setError("Нужны 24 символа от 0 до 9 и от A до F");return;}
            discover("",secret);
        });
    }
    private void camera(){
        if(checkSelfPermission(android.Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED){
            requestPermissions(new String[]{android.Manifest.permission.CAMERA},CAMERA);
            return;
        }
        startPage("Сканировать QR",this::addContact);
        text(body,"Поместите весь QR-код в кадр, оставив белую рамку по краям.",16,INK);
        TextureView preview=new TextureView(this);
        int size=Math.min(root.getWidth()-dp(40),Math.max(dp(210),root.getHeight()-dp(320)));
        LinearLayout.LayoutParams params=new LinearLayout.LayoutParams(size,size);
        params.gravity=Gravity.CENTER_HORIZONTAL;
        body.addView(preview,params);
        TextView hint=text(body,"Включаем камеру…",15,MUTED);
        Button capture=button(body,"Снять QR-код",true,()->{});
        capture.setEnabled(false);
        capture.setOnClickListener(v->{
            if(scanner==null)return;
            capture.setEnabled(false);
            hint.setText("Снимаем…");
            scanner.capture();
        });
        button(body,"Выбрать изображение",false,()->{addContact();pick();});
        scanner=new QrScanner(preview,new QrScanner.Listener(){
            public void ready(){hint.setText("Наведите камеру и нажмите кнопку.");capture.setEnabled(true);}
            public void captured(){hint.setText("Кадр снят. Можно убрать телефон.");}
            public void retry(){
                hint.setText("Код не распознан. Измените расстояние или освещение.");
                capture.setText("Снять ещё раз");capture.setEnabled(true);
            }
            public void found(JSONObject card){confirmCard(card);}
            public void unavailable(){addContact();toast("Камера недоступна. Выберите изображение или введите код.");}
        });
    }
    private void confirmCard(JSONObject card){
        startPage("Проверить контакт",this::addContact);
        LinearLayout panel=panel();
        text(panel,card.optString("name"),24,INK);
        text(panel,"Сравните отпечаток с тем, что показано на устройстве собеседника.",16,MUTED);
        text(panel,fingerprint(card),16,TEAL).setTypeface(Typeface.MONOSPACE);
        button(panel,"Совпадает, добавить",true,()->
            request(()->Bridge.run("add",card.optString("print"),""),v->{
                data=v;
                discover(card.optString("id"),"qr");
            },"Карточка уже добавлена или отклонена"));
        button(panel,"Другой код",false,this::addContact);
    }
    private BroadcastReceiver search;
    private void stopSearch(){
        if(search==null)return;
        unregisterReceiver(search);
        search=null;
        if(permitted()&&adapter()!=null)adapter().cancelDiscovery();
    }
    private void discover(String id,String secret){
        startRadio();
        if(radio==null||!adapter().isEnabled()){toast("Включите Bluetooth и разрешите поиск устройств");return;}
        startPage("Телефоны рядом",this::addContact);
        navigation(1);
        BluetoothAdapter bt=adapter();
        TextView status=text(body,"Идёт поиск. Выберите телефон собеседника.",16,MUTED);
        LinearLayout devices=column();body.addView(devices);
        Set<BluetoothDevice> found=new HashSet<>();
        java.util.function.Consumer<BluetoothDevice> add=d->{
            if(d==null||!found.add(d))return;
            String name=d.getName()==null?"Телефон":d.getName();
            button(devices,name+" · "+d.getAddress(),false,()->{
                stopSearch();
                status.setText("Устанавливаем связь…");
                devices.removeAllViews();
                int epoch=generation;
                if(radio!=null)radio.meet(d,id,secret,()->runOnUiThread(()->{
                    if(epoch==generation&&adding)status.setText("Связаться не удалось. Проверьте код и повторите поиск.");
                }));
            });
        };
        button(body,"Повторить поиск",false,()->discover(id,secret));
        for(BluetoothDevice d:bt.getBondedDevices())add.accept(d);
        search=new BroadcastReceiver(){
            public void onReceive(Context ctx,Intent intent){
                if(search!=this)return;
                if(BluetoothAdapter.ACTION_DISCOVERY_FINISHED.equals(intent.getAction())){
                    status.setText(found.isEmpty()?"Устройства не найдены. Проверьте видимость телефона.":"Выберите телефон собеседника.");
                }else add.accept(intent.getParcelableExtra(BluetoothDevice.EXTRA_DEVICE));
            }
        };
        IntentFilter filter=new IntentFilter(BluetoothDevice.ACTION_FOUND);
        filter.addAction(BluetoothAdapter.ACTION_DISCOVERY_FINISHED);
        if(Build.VERSION.SDK_INT>=33)registerReceiver(search,filter,Context.RECEIVER_EXPORTED);
        else registerReceiver(search,filter);
        bt.cancelDiscovery();
        if(!bt.startDiscovery())status.setText("Поиск не запустился. Проверьте доступ к Bluetooth.");
    }
    @Override public void onRequestPermissionsResult(int code,String[] permissions,int[] grants){
        super.onRequestPermissionsResult(code,permissions,grants);
        if(code==ALERTS){
            if(grants.length==0||grants[0]!=PackageManager.PERMISSION_GRANTED)toast("Уведомления можно включить в профиле.");
            return;
        }
        if(code==CAMERA){
            if(data!=null&&adding&&grants.length>0&&grants[0]==PackageManager.PERMISSION_GRANTED)camera();
            else toast("Нет доступа к камере. Можно выбрать файл или ввести код.");
            return;
        }
        if(permitted())startRadio();else toast("Для автоматического обмена разрешите доступ к Bluetooth");
    }
    private void clear(){clear(false);}
    private void clear(boolean keep){
        personal=null;bioField=null;shareProfile=null;
        if(contactDetails!=null){contactDetails.dismiss();contactDetails=null;}
        if(reactions!=null){reactions.dismiss();reactions=null;}
        exporting=null;filePeer=null;
        cancelBiometric();
        generation++;busy=false;stopSearch();adding=false;showingProfile=false;
        if(scanner!=null){scanner.close();scanner=null;}
        if(radio!=null)radio.cancelInvite();
        if(!keep)SyncService.disconnect(this,true);
        if(progress!=null)progress.dismiss();
        progress=null;radio=null;current=null;data=null;drafts.clear();
        File cached=qr;
        WORK.execute(()->cached.delete());
    }
    private void lock(){pendingChat=null;ResumeReceiver.forget(this);clear();login();}
    private void hideProfile(){clear(SyncService.keeping());login();}
    @Override protected void onStart(){
        super.onStart();
        started=true;
        SyncService.attach(this);
        if(data!=null){startRadio();refresh();}
    }
    @Override protected void onResume(){
        super.onResume();
        resumed=true;
        readIfVisible();
    }
    @Override protected void onPause(){
        resumed=false;
        if(scanner!=null)addContact();
        super.onPause();
    }
    @Override protected void onStop(){
        super.onStop();
        cancelBiometric();
        started=false;
        SyncService.detach(this);
        if(!external && (data!=null||busy) && preferences().getBoolean("lockOnStop",true)){
            hideProfile();
        }else if(!SyncService.keeping() && radio!=null){
            SyncService.disconnect(this,false);
            radio=null;
        }
    }
    @Override protected void onDestroy(){
        if(data!=null||busy)clear(SyncService.keeping());
        super.onDestroy();
    }
    @Override public void onBackPressed(){
        if(busy)return;
        if(data==null){finish();return;}
        if(scanner!=null||search!=null)addContact();else if(current!=null||showingProfile||adding)contacts();else moveTaskToBack(true);
    }
}
