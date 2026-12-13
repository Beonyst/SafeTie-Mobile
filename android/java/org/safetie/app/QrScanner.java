package org.safetie.app;

import android.annotation.SuppressLint;
import android.content.Context;
import android.graphics.*;
import android.hardware.camera2.*;
import android.hardware.camera2.params.StreamConfigurationMap;
import android.media.Image;
import android.media.ImageReader;
import android.os.*;
import android.util.Size;
import android.view.*;
import java.io.*;
import java.nio.ByteBuffer;
import java.util.Arrays;
import org.json.JSONObject;

/** Camera2 preview with one cropped luminance frame at a time for the binary QR decoder. */
final class QrScanner implements TextureView.SurfaceTextureListener, Closeable {
    interface Listener {
        void found(JSONObject card);
        void unavailable();
        void ready();
        void captured();
        void retry();
    }
    private final TextureView view;
    private final Listener listener;
    private final HandlerThread thread = new HandlerThread("SafeTie QR");
    private final Handler worker;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile boolean closed;
    private CameraDevice device;
    private CameraCaptureSession session;
    private Surface surface;
    private ImageReader reader;
    private boolean ready, requested;
    private CaptureRequest preview;
    private final Runnable timeout=()->{if(requested)fail();};
    void capture(){
        worker.post(()->{
            if(closed||!ready||requested)return;
            requested=true;
            worker.postDelayed(timeout,3000);
        });
    }

    QrScanner(TextureView view, Listener listener) {
        this.view = view;
        this.listener = listener;
        thread.start();
        worker = new Handler(thread.getLooper());
        view.setSurfaceTextureListener(this);
        if (view.isAvailable()) onSurfaceTextureAvailable(view.getSurfaceTexture(), view.getWidth(), view.getHeight());
    }
    private void fail() { main.post(() -> { if (!closed) listener.unavailable(); }); }

    @SuppressLint("MissingPermission")
    public void onSurfaceTextureAvailable(SurfaceTexture texture,int width,int height) {
        if (closed) return;
        try {
            CameraManager manager = view.getContext().getSystemService(CameraManager.class);
            for (String id : manager.getCameraIdList()) {
                CameraCharacteristics c = manager.getCameraCharacteristics(id);
                if (!Integer.valueOf(CameraCharacteristics.LENS_FACING_BACK).equals(c.get(CameraCharacteristics.LENS_FACING))) continue;
                StreamConfigurationMap map = c.get(CameraCharacteristics.SCALER_STREAM_CONFIGURATION_MAP);
                if (map == null) continue;
                Size best = null;
                for (Size s : map.getOutputSizes(ImageFormat.YUV_420_888)) {
                    if (s.getWidth()>1920 || s.getHeight()>1080 ||
                        !Arrays.asList(map.getOutputSizes(SurfaceTexture.class)).contains(s)) continue;
                    if (best==null || s.getHeight()>best.getHeight()) best=s;
                }
                if (best==null) continue;
                final int w=best.getWidth(), h=best.getHeight();
                texture.setDefaultBufferSize(w,h);
                // Square preview and matching crop in the decoder.
                Matrix matrix=new Matrix();
                int rotation=view.getDisplay().getRotation();
                float aspect=(float)w/h;
                boolean portrait=(c.get(CameraCharacteristics.SENSOR_ORIENTATION)%180)!=0;
                matrix.setScale(portrait?1:aspect,portrait?aspect:1,width/2f,height/2f);
                matrix.postRotate(-90f*rotation,width/2f,height/2f);
                view.setTransform(matrix);
                surface=new Surface(texture);
                reader=ImageReader.newInstance(w,h,ImageFormat.YUV_420_888,3);
                reader.setOnImageAvailableListener(this::read,worker);
                manager.openCamera(id,new CameraDevice.StateCallback(){
                    public void onOpened(CameraDevice d){
                        if(closed){d.close();return;}
                        device=d;
                        try{
                            CaptureRequest.Builder request=d.createCaptureRequest(CameraDevice.TEMPLATE_PREVIEW);
                            request.addTarget(surface);
                            request.addTarget(reader.getSurface());
                            int[] modes=c.get(CameraCharacteristics.CONTROL_AF_AVAILABLE_MODES);
                            if(modes!=null)for(int mode:modes)if(mode==CaptureRequest.CONTROL_AF_MODE_CONTINUOUS_PICTURE)
                                request.set(CaptureRequest.CONTROL_AF_MODE,mode);
                            d.createCaptureSession(Arrays.asList(surface,reader.getSurface()),new CameraCaptureSession.StateCallback(){
                                public void onConfigured(CameraCaptureSession s){
                                    if(closed){s.close();return;}
                                    session=s;
                                    try{
                                        preview=request.build();
                                        s.setRepeatingRequest(preview,null,worker);
                                    }
                                    catch(Exception e){fail();}
                                }
                                public void onConfigureFailed(CameraCaptureSession s){fail();}
                            },worker);
                        }catch(Exception e){fail();}
                    }
                    public void onDisconnected(CameraDevice d){d.close();fail();}
                    public void onError(CameraDevice d,int error){d.close();fail();}
                },worker);
                return;
            }
        } catch(Exception ignored) { }
        fail();
    }

    private void read(ImageReader source){
        if(closed)return;
        byte[] pixels;
        int side;
        try(Image frame=source.acquireLatestImage()){
            if(frame==null)return;
            if(!ready){
                ready=true;
                main.post(()->{if(!closed)listener.ready();});
            }
            if(!requested)return;
            requested=false;
            worker.removeCallbacks(timeout);
            Image.Plane y=frame.getPlanes()[0];
            ByteBuffer buffer=y.getBuffer();
            side=Math.min(frame.getWidth(),frame.getHeight());
            int left=(frame.getWidth()-side)/2,top=(frame.getHeight()-side)/2;
            pixels=new byte[side*side];
            for(int r=0;r<side;r++){
                buffer.position((r+top)*y.getRowStride()+left);
                buffer.get(pixels,r*side,side);
            }
            session.stopRepeating();
            main.post(()->{if(!closed)listener.captured();});
        }catch(Exception e){if(!closed)fail();return;}
        if(closed)return;
        try{
            String result=Bridge.frame(pixels,side);
            if(result!=null){
                JSONObject card=new JSONObject(result);
                main.post(()->{if(!closed)listener.found(card);});
                return;
            }
        }catch(Exception ignored){
            // A frame without a valid contact can be retaken.
        }finally{Arrays.fill(pixels,(byte)0);}
        if(closed)return;
        try{
            session.setRepeatingRequest(preview,null,worker);
            main.post(()->{if(!closed)listener.retry();});
        }catch(Exception e){fail();}
    }
    public void close(){
        if(closed)return;
        closed=true;
        view.setSurfaceTextureListener(null);
        worker.post(()->{
            if(session!=null)session.close();
            if(device!=null)device.close();
            if(reader!=null)reader.close();
            if(surface!=null)surface.release();
            thread.quitSafely();
        });
    }
    public boolean onSurfaceTextureDestroyed(SurfaceTexture texture){close();return true;}
    public void onSurfaceTextureUpdated(SurfaceTexture texture){}
    public void onSurfaceTextureSizeChanged(SurfaceTexture texture,int w,int h){}
}
