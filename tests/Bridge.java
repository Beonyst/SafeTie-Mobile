package org.safetie.app;

import java.io.*;
import java.nio.file.*;
import java.util.concurrent.TimeUnit;
import java.util.regex.*;

/** JVM-only peer fixture. Runs the real JNI library in two independent processes. */
public final class Bridge {
    static { System.loadLibrary("safetie_mobile"); }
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
        run("unlock",":memory:","test-fixture-pass",local,null);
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
        if(!run("arrivals","","","",null).equals("{\"count\":0}"))throw new AssertionError("baseline");
        String code="010203040506070809ABCDEF";
        String route=dial?"01:23:45:67:89:AB":"";
        run("auto","",code,route,stream);
        if(!run("list","","","",null).contains(id))throw new AssertionError("reciprocal add");
        run("send",id,"from-"+local,"",null);
        if(!dial)disconnects();
        String role=dial?"dial":"accept";
        String uuid=field(run("uuid",id,role,"",null),"uuid");
        stream.output.writeUTF(uuid);stream.output.flush();
        if(!uuid.equals(stream.input.readUTF()))throw new AssertionError("UUID mismatch");
        run("auto",dial?id:"","",route,stream);
        String history=run("list","","","",null);
        if(!history.contains("from-"+other)||!history.contains("from-"+local))throw new AssertionError("history");
        run("auto",dial?id:"","",route,stream);
        if(!run("arrivals","","","",null).equals("{\"count\":1}"))throw new AssertionError("duplicate or missing arrival");
        String confirmed=run("list","","","",null);
        if(!confirmed.contains("\"status\":\"Доставлено\""))throw new AssertionError("receipt");
        byte[] binary=new byte[5101];
        for(int i=0;i<binary.length;i++)binary[i]=(byte)(i+(dial?1:0));
        run("file",id,local+".bin",java.util.Base64.getEncoder().encodeToString(binary),null);
        run("auto",dial?id:"","",route,stream);
        String files=run("list","","","",null);
        for(int i=0;i<binary.length;i++)binary[i]=(byte)(i+(dial?0:1));
        if(!files.contains(other+".bin") || !files.contains(java.util.Base64.getEncoder().encodeToString(binary)))
            throw new AssertionError("attachment roundtrip");
        run("lock","","","",null);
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
            Files.deleteIfExists(base);
        }
    }
}
