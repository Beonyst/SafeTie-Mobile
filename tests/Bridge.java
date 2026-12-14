package org.safetie.app;

import java.io.*;
import java.nio.file.*;
import java.util.concurrent.TimeUnit;
import java.util.regex.*;

/** JVM-only peer fixture. Runs the real JNI library in two independent processes. */
public final class Bridge {
    static { System.loadLibrary("safetie_mobile"); }
    private static native boolean background(String path,byte[] buffer,boolean restore);
    private static native String frame(byte[] pixels,int side);
    private static native String call(String op,String a,String b,String c,Pipe stream);
    static final class Pipe {
        final DataInputStream input;
        final DataOutputStream output;
        Pipe(InputStream i,OutputStream o) {
            input=new DataInputStream(i);output=new DataOutputStream(o);
        }
        public void readRecord(byte[] b)throws IOException{input.readFully(b);}
        public void sendRecord(byte[] b)throws IOException{output.write(b);output.flush();}
    }
    static String run(String op,String a,String b,String c,Pipe socket){
        String data=call(op,a,b,c,socket);
        if(data==null||data.contains("\"error\":true"))throw new AssertionError(op);
        return data;
    }
    static String field(String data,String key){
        Matcher match=Pattern.compile("\""+key+"\":\"([a-fA-F0-9]+)\"").matcher(data);
        if(!match.find())throw new AssertionError(key);
        return match.group(1);
    }
    static void disconnects(){
        Thread.UncaughtExceptionHandler previous=Thread.getDefaultUncaughtExceptionHandler();
        java.util.concurrent.atomic.AtomicReference<Throwable> escaped=new java.util.concurrent.atomic.AtomicReference<>();
        Thread.setDefaultUncaughtExceptionHandler((thread,error)->escaped.compareAndSet(null,error));
        try{
            InputStream closed=new InputStream(){
                public int read()throws IOException{throw new IOException("bt socket closed, read return: -1");}
            };
            OutputStream broken=new OutputStream(){
                public void write(int b)throws IOException{throw new IOException("broken pipe");}
            };
            for(Pipe pipe:new Pipe[]{new Pipe(closed,OutputStream.nullOutputStream()),
                    new Pipe(new ByteArrayInputStream(new byte[5]),OutputStream.nullOutputStream()),
                    new Pipe(InputStream.nullInputStream(),broken)}){
                if(!"{\"error\":true}".equals(call("auto","","","",pipe)))
                    throw new AssertionError("disconnect accepted");
                if(escaped.get()!=null)throw new AssertionError("uncaught JNI exception",escaped.get());
            }
        }finally{Thread.setDefaultUncaughtExceptionHandler(previous);}
    }
    static void exchange(Path dir,boolean dial,Pipe stream)throws Exception{
        String local=dial?"alpha":"beta", other=dial?"beta":"alpha";
        Path db=dir.resolve(local+".redb");
        run("unlock",db.toString(),"test-fixture-pass",local,null);
        byte[] key=new byte[32];
        if(!background("",key,false))throw new AssertionError("export");
        byte[] wrong=key.clone();wrong[0]^=1;
        if(background(db.toString(),wrong,true))throw new AssertionError("wrong live key");
        run("lock","","","",null);
        if(background(db.toString(),wrong,true))throw new AssertionError("wrong stored key");
        if(!background(db.toString(),key,true))throw new AssertionError("restore");
        java.util.Arrays.fill(key,(byte)0);
        java.util.Arrays.fill(wrong,(byte)0);
        if(!call("unlock",":memory:","wrong-passphrase","",null).contains("\"error\""))throw new AssertionError("invalid password");
        run("unlock",":memory:","test-fixture-pass","",null);
        run("qr",dir.resolve(local+".png").toString(),"","",null);
        stream.output.writeByte(7);stream.output.flush();
        if(stream.input.readByte()!=7)throw new AssertionError("ready");
        String card=run("scan",dir.resolve(other+".png").toString(),"","",null);
        String id=field(card,"id");
        java.awt.image.BufferedImage image=javax.imageio.ImageIO.read(dir.resolve(other+".png").toFile());
        int side=image.getWidth();
        byte[] pixels=new byte[side*side];
        for(int y=0;y<side;y++)for(int x=0;x<side;x++)pixels[y*side+x]=(byte)image.getRGB(x,y);
        if(!id.equals(field(frame(pixels,side),"id")))throw new AssertionError("camera");
        if(!run("arrivals","","","",null).equals("{\"chats\":[]}"))throw new AssertionError("baseline");
        String code="010203040506070809ABCDEF";
        String route=dial?"01:23:45:67:89:AB":"";
        run("auto","",code,route,stream);
        if(!run("list","","","",null).contains(id))throw new AssertionError("reciprocal add");
        String png=java.util.Base64.getEncoder().encodeToString(Files.readAllBytes(dir.resolve(local+".png")));
        run("saveProfile","bio-"+local,"share:replace",png,null);
        String first=run("send",id,"from-"+local,"",null);
        String revision=field(first,"revision");
        String same=run("changes",revision,"","",null);
        if(!same.contains("\"history\":[0]")||same.contains("from-"))throw new AssertionError("unchanged row");
        String stale=run("changes","obsolete","","",null);
        if(!stale.contains("from-"+local))throw new AssertionError("stale revision");
        if(!dial)disconnects();
        String role=dial?"dial":"accept";
        String uuid=field(run("uuid",id,role,"",null),"uuid");
        stream.output.writeUTF(uuid);stream.output.flush();
        if(!uuid.equals(stream.input.readUTF()))throw new AssertionError("UUID mismatch");
        run("auto",dial?id:"","",route,stream);
        String header=run("chatAvatar",id,"","",null);
        if(!header.contains("iVBOR")||!run("chatAvatar",id,field(header,"revision"),"",null).equals("{}"))
            throw new AssertionError("chat avatar refresh");
        String remote=run("contactProfile",id,"","",null);
        if(!remote.contains("bio-"+other)||!remote.contains("\"avatar\":\"iVBOR"))throw new AssertionError("remote profile");
        String history=run("list","","","",null);
        if(!history.contains("from-"+other)||!history.contains("from-"+local))throw new AssertionError("history");
        run("auto",dial?id:"","",route,stream);
        if(!run("arrivals","","","",null).equals("{\"chats\":[\""+id+"\"]}"))throw new AssertionError("duplicate or missing arrival");
        String confirmed=run("list","","","",null);
        if(!confirmed.contains("\"status\":\"Доставлено\""))throw new AssertionError("receipt");
        String post=field(confirmed,"post");
        run("react",id,post,"4",null);
        String reacted=run("list","","","",null);
        if(!reacted.contains("\"mine\":16"))throw new AssertionError("reaction");
        run("saveProfile","Тест","private:keep","",null);
        if(!run("profile","","","",null).contains("Тест"))throw new AssertionError("profile");
        String receipt=run("changes",revision,"","",null);
        if(!receipt.contains("from-"+local)||!receipt.contains("Доставлено"))throw new AssertionError("receipt change");
        byte[] binary=new byte[5101];
        for(int i=0;i<binary.length;i++)binary[i]=(byte)(i+(dial?1:0));
        run("file",id,local+".bin",java.util.Base64.getEncoder().encodeToString(binary),null);
        run("auto",dial?id:"","",route,stream);
        if(!run("contactProfile",id,"","",null).equals("{\"avatar\":\"\",\"bio\":\"\"}"))throw new AssertionError("withdraw profile");
        if(!run("chatAvatar",id,field(header,"revision"),"",null).contains("\"avatar\":\"\""))
            throw new AssertionError("hidden chat avatar");
        String files=run("list","","","",null);
        for(int i=0;i<binary.length;i++)binary[i]=(byte)(i+(dial?0:1));
        if(!files.contains(other+".bin") || !files.contains(java.util.Base64.getEncoder().encodeToString(binary)))
            throw new AssertionError("attachment roundtrip");
        Matcher versions=Pattern.compile("\"revision\":\"([a-f0-9]+)\"").matcher(files);
        java.util.StringJoiner known=new java.util.StringJoiner(",");
        while(versions.find())known.add(versions.group(1));
        String diff=run("changes",known.toString(),"","",null);
        if(!diff.contains("\"history\":[0,1,2,3]")||diff.contains("bytes"))throw new AssertionError("file reuse");
        String appended=run("send",id,"next-"+local,known.toString(),null);
        if(!appended.contains("next")||appended.contains("bytes")||appended.contains("from-"))
            throw new AssertionError("append");
        run("auto",dial?id:"","",route,stream);
        if(!run("list","","","",null).contains("next-"+other))
            throw new AssertionError("reply after attachment");
        run("lock","","","",null);
        Files.delete(db);
    }
    public static void main(String[] args)throws Exception{
        if(args.length!=0){
            exchange(Path.of(args[0]),false,new Pipe(System.in,System.out));
            return;
        }
        Path base=Files.createTempDirectory("safetie-test");
        Process peer=new ProcessBuilder(Path.of(System.getProperty("java.home"),"bin","java").toString(),
            "-Djava.library.path="+System.getProperty("java.library.path"),"-cp",System.getProperty("java.class.path"),
            Bridge.class.getName(),base.toString()).redirectError(ProcessBuilder.Redirect.INHERIT).start();
        try{
            peer.onExit().orTimeout(30,TimeUnit.SECONDS).exceptionally(e->{peer.destroyForcibly();return null;});
            exchange(base,true,new Pipe(peer.getInputStream(),peer.getOutputStream()));
            if(peer.waitFor()!=0)throw new AssertionError("peer");
            System.out.println("PASS: QR, UUID, authenticated handshake and bidirectional JNI sync");
        }finally{
            peer.destroyForcibly();
            Files.deleteIfExists(base.resolve("alpha.png"));
            Files.deleteIfExists(base.resolve("beta.png"));
            Files.deleteIfExists(base.resolve("alpha.redb"));
            Files.deleteIfExists(base.resolve("beta.redb"));
            Files.deleteIfExists(base);
        }
    }
}
