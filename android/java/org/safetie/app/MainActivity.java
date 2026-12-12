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
    private static final int INK=0xff163332, TEAL=0xff006859, BG=0xfff5f8f5,
        MINT=0xffc8f6d8, WHITE=Color.WHITE, MUTED=0xff546b68;
    private static final int PICK=11, SAVE=12, CONNECT=13;
    private static final ExecutorService WORK=Executors.newSingleThreadExecutor(
        r -> new Thread(null,r,"SafeTie",8*1024*1024));
    private LinearLayout root, body;
    private ScrollView scroll;
    private File db, qr;
    private JSONObject data;
    private String current;
    private final Map<String,String> drafts=new HashMap<>();
    private boolean busy, external;
    private int generation;
    private Radio radio;
    private AlertDialog progress;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        db=new File(getNoBackupFilesDir(),"profile.redb");
        qr=new File(getCacheDir(),"card.png");
        root=column();
        root.setOnApplyWindowInsetsListener((v,i)->{
            v.setPadding(i.getSystemWindowInsetLeft(),i.getSystemWindowInsetTop(),
                i.getSystemWindowInsetRight(),i.getSystemWindowInsetBottom());
            return i;
        });
        setContentView(root);
        login();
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
    private TextView text(LinearLayout p,String value,int size,int color){
        TextView t=new TextView(this);
        t.setText(value);t.setTextColor(color);t.setTextSize(size);t.setPadding(0,dp(5),0,dp(5));
        if(size>=20)t.setTypeface(Typeface.DEFAULT_BOLD);
        p.addView(t);return t;
    }
    private Button button(LinearLayout p,String title,boolean strong,Runnable action){
        Button b=new Button(this);
        b.setAllCaps(false);b.setText(title);b.setTextSize(15);
        b.setTextColor(strong?WHITE:TEAL);b.setBackground(box(strong?TEAL:MINT,15));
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
        LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.setMargins(0,dp(6),0,dp(6));p.addView(e,lp);
        return e;
    }
    private void startPage(String title,Runnable back){
        root.removeAllViews();
        LinearLayout top=row(root);top.setPadding(dp(14),dp(6),dp(14),dp(6));
        if(back!=null)button(top,"‹",false,back).setMinWidth(dp(46));
        TextView heading=text(top,"  "+title,22,INK);
        heading.setLayoutParams(weight());heading.setSingleLine(true);heading.setEllipsize(TextUtils.TruncateAt.END);
        if(data!=null)button(top,"Закрыть",false,this::lock);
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
                radio=null;
                if(result==null)toast(failure);else onSuccess.accept(result);
            });
        });
    }
    private void login(){
        startPage("SafeTie",null);
        boolean fresh=!db.exists();
        LinearLayout cover=column();
        cover.setBackground(box(INK,22));cover.setPadding(dp(22),dp(22),dp(22),dp(22));
        body.addView(cover,new LinearLayout.LayoutParams(-1,-2));
        ImageView logo=new ImageView(this);logo.setImageResource(R.drawable.logo);
        cover.addView(logo,dp(52),dp(52));
        text(cover,"На связи без интернета",23,WHITE);
        text(cover,"Личный профиль и переписка хранятся на телефоне.",15,MINT);
        text(body,fresh?"Создать профиль":"Открыть профиль",23,INK);
        EditText name=fresh?input(body,"Ваше имя",false):null;
        EditText pass=input(body,"Пароль",true);
        EditText confirm=fresh?input(body,"Повторите пароль",true):null;
        text(body,"Не менее 12 байтов. Восстановления пароля нет.",14,MUTED);
        button(body,fresh?"Создать профиль":"Войти",true,()->{
            String n=fresh?name.getText().toString().trim():"",pw=pass.getText().toString();
            if(fresh&&(n.isEmpty()||n.getBytes(StandardCharsets.UTF_8).length>64||n.chars().anyMatch(Character::isISOControl))){toast("Введите имя длиной до 64 байтов");return;}
            if(pw.getBytes(StandardCharsets.UTF_8).length<12||(fresh&&!pw.contentEquals(confirm.getText()))){toast("Проверьте длину и повтор пароля");return;}
            pass.setText("");if(fresh)confirm.setText("");
            request(()->Bridge.run("unlock",db.getPath(),pw,n,null),v->{data=v;contacts();},"Не удалось открыть профиль. Проверьте пароль.");
        });
    }
    private void contacts(){
        current=null;startPage("SafeTie",null);
        text(body,data.optJSONObject("me").optString("name"),22,INK);
        LinearLayout actions=row(body);
        button(actions,"Мой QR",false,this::myCode).setLayoutParams(weight());
        button(actions,"+ Контакт",true,this::pick).setLayoutParams(weight());
        text(body,"Диалоги",22,INK);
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
            text(item,c.optString("name"),19,INK).setTypeface(Typeface.DEFAULT_BOLD);
            TextView subtitle=text(item,preview,15,MUTED);subtitle.setMaxLines(1);subtitle.setEllipsize(TextUtils.TruncateAt.END);
            LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-1,-2);lp.bottomMargin=dp(8);body.addView(item,lp);
            item.setOnClickListener(v->{if(!busy)chat(c);});
        }
    }
    private String fingerprint(JSONObject card){return card.optString("print").replaceAll("(.{8})(?!$)","$1 ");}
    private void myCode(){
        request(()->Bridge.run("qr",qr.getPath(),""),v->{
            startPage("Мой QR",this::contacts);
            ImageView image=new ImageView(this);image.setAdjustViewBounds(true);
            image.setImageBitmap(BitmapFactory.decodeFile(qr.getPath()));body.addView(image,-1,-2);
            text(body,v.optString("name"),20,INK);
            text(body,fingerprint(v),15,TEAL).setTypeface(Typeface.MONOSPACE);
            text(body,"Показывайте код только при личной встрече.",15,MUTED);
            button(body,"Сохранить PNG",true,()->{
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
        if(requestCode==SAVE){
            request(()->{
                try(InputStream in=new FileInputStream(qr);OutputStream out=getContentResolver().openOutputStream(uri)){
                    byte[] buf=new byte[8192];int n;while((n=in.read(buf))!=-1)out.write(buf,0,n);
                }
                return new JSONObject();
            },v->toast("QR сохранён"),"Ошибка записи");
        }else if(requestCode==PICK){
            request(()->scan(uri),card->new AlertDialog.Builder(this).setTitle(card.optString("name"))
                .setMessage("Сравните отпечаток с устройством собеседника\n\n"+fingerprint(card))
                .setNegativeButton("Отмена",null).setPositiveButton("Совпадает",(d,i)->
                    request(()->Bridge.run("add",card.optString("print"),""),v->{data=v;contacts();},"Карточка уже добавлена или отклонена"))
                .show(),"Не удалось распознать код. Используйте PNG или чёткий снимок одного QR до 4096 × 4096.");
        }
    }
    private void chat(JSONObject card){
        current=card.optString("id");
        String id=current;
        startPage(card.optString("name"),this::contacts);
        LinearLayout actions=row(body);
        button(actions,"Принять",false,()->choose(card,false)).setLayoutParams(weight());
        button(actions,"Подключиться",true,()->choose(card,true)).setLayoutParams(weight());
        text(body,"Bluetooth  ·  Срок хранения 7 дней",14,MUTED);
        JSONArray history=data.optJSONArray("history");
        DateFormat fmt=DateFormat.getDateTimeInstance(DateFormat.SHORT,DateFormat.SHORT);
        for(int i=0;i<history.length();i++){
            JSONObject m=history.optJSONObject(i);
            if(!id.equals(m.optString("id")))continue;
            boolean out=m.optBoolean("out");
            LinearLayout bubble=column();bubble.setBackground(box(out?MINT:WHITE,16));
            bubble.setPadding(dp(13),dp(6),dp(13),dp(6));
            LinearLayout.LayoutParams lp=new LinearLayout.LayoutParams(-2,-2);
            lp.setMargins(out?dp(42):0,dp(6),out?0:dp(42),0);lp.gravity=out?Gravity.END:Gravity.START;
            body.addView(bubble,lp);
            text(bubble,m.optString("text"),17,INK);
            text(bubble,(out?"В очереди · ":"")+fmt.format(new Date(m.optLong("time"))),12,MUTED);
        }
        button(body,"Данные контакта",false,()->new AlertDialog.Builder(this)
            .setTitle(card.optString("name")).setMessage(fingerprint(card)+"\n\nУдаление контакта не отзывает уже переданные письма.")
            .setNegativeButton("Назад",null).setPositiveButton("Удалить контакт",(d,i)->
                request(()->Bridge.run("remove",id,""),v->{drafts.remove(id);data=v;contacts();},"Ошибка удаления")).show());
        LinearLayout bar=row(root);bar.setPadding(dp(12),dp(6),dp(12),dp(10));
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
            request(()->Bridge.run("send",id,msg),v->{drafts.remove(id);data=v;chat(card);},"Не удалось сохранить сообщение");
        });
        scroll.post(()->scroll.fullScroll(View.FOCUS_DOWN));
    }
    private void choose(JSONObject card,boolean dial){
        if(Build.VERSION.SDK_INT>=31&&checkSelfPermission(android.Manifest.permission.BLUETOOTH_CONNECT)!=PackageManager.PERMISSION_GRANTED){
            requestPermissions(new String[]{android.Manifest.permission.BLUETOOTH_CONNECT},CONNECT);
            return;
        }
        BluetoothManager manager=getSystemService(BluetoothManager.class);
        BluetoothAdapter adapter=manager==null?null:manager.getAdapter();
        if(adapter==null||!adapter.isEnabled()){toast("Включите Bluetooth в настройках");return;}
        List<BluetoothDevice> devices=new ArrayList<>(adapter.getBondedDevices());
        if(devices.isEmpty()){toast("Сначала выполните сопряжение в настройках Bluetooth");return;}
        String[] names=new String[devices.size()];
        for(int i=0;i<names.length;i++){
            BluetoothDevice device=devices.get(i);
            names[i]=device.getName()+" · "+device.getAddress();
        }
        new AlertDialog.Builder(this).setTitle("Сопряжённое устройство").setItems(names,(d,i)->{
            Radio task=new Radio();radio=task;
            progress=new AlertDialog.Builder(this).setTitle(dial?"Подключение":"Ожидание · 30 секунд")
                .setMessage(dial?"На другом телефоне нажмите «Принять».":"Выберите этот телефон на втором устройстве.")
                .setCancelable(false).setNegativeButton("Отменить",(x,y)->task.close()).show();
            request(()->task.sync(adapter,devices.get(i),card.optString("id"),dial),v->{
                data=v;chat(card);toast("Обмен завершён");
            },"Обмен прерван. Проверьте контакт, сопряжение и режим приёма.");
        }).show();
    }
    @Override public void onRequestPermissionsResult(int code,String[] permissions,int[] grants){
        super.onRequestPermissionsResult(code,permissions,grants);
        if(code==CONNECT)toast(grants.length>0&&grants[0]==PackageManager.PERMISSION_GRANTED?
            "Разрешение получено. Выберите действие ещё раз.":"Для обмена требуется доступ к Bluetooth");
    }
    private void clear(){
        generation++;busy=false;
        if(radio!=null)radio.close();
        if(progress!=null)progress.dismiss();
        progress=null;radio=null;current=null;data=null;drafts.clear();
        File cached=qr;
        WORK.execute(()->{
            try{Bridge.run("lock","","");}catch(Exception ignored){}
            cached.delete();
        });
    }
    private void lock(){clear();login();}
    @Override protected void onStop(){
        super.onStop();
        if(!external&&(data!=null||busy))lock();
    }
    @Override protected void onDestroy(){clear();super.onDestroy();}
    @Override public void onBackPressed(){
        if(busy)return;
        if(data==null){finish();return;}
        if(current!=null)contacts();else lock();
    }
}
