package uk.g0hvr.radiodeck;

import android.app.Activity;
import android.content.*;
import android.content.pm.PackageManager;
import android.graphics.*;
import android.net.Uri;
import android.os.*;
import android.util.Base64;
import android.webkit.*;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.widget.FrameLayout;
import java.io.*;
import java.util.*;
import java.util.concurrent.*;
import org.json.JSONObject;

public final class DeckActivity extends Activity {
    private static final String ORIGIN = "https://radio-deck.invalid/";
    private static final int PICK = 41, SAVE = 42, NEARBY = 43;
    private static final Set<String> FILES = new HashSet<>(Arrays.asList(
        "index.html","deck.css","deck.mjs","pictures.mjs","native.mjs","shared/link.mjs","shared/data.mjs","shared/demo.mjs"));
    private final ExecutorService files = Executors.newSingleThreadExecutor();
    private WebView web;
    private BleLink ble;
    private int fileRequest;
    private byte[] saving;

    @Override public void onCreate(Bundle state) {
        super.onCreate(state);
        if (Build.VERSION.SDK_INT < 35) {
            getWindow().setStatusBarColor(0xff080d0d);
            getWindow().setNavigationBarColor(0xff080d0d);
        }
        ble = new BleLink(this);
        web = new WebView(this);
        web.setBackgroundColor(0xff080d0d);
        web.getSettings().setJavaScriptEnabled(true);
        web.getSettings().setAllowFileAccess(false);
        web.getSettings().setAllowContentAccess(false);
        web.setWebChromeClient(new WebChromeClient());
        web.setWebViewClient(new WebViewClient() {
            @Override public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest r) { return true; }
            @Override public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest r) {
                String url = r.getUrl().toString();
                if (url.startsWith(ORIGIN)) {
                    String file = url.substring(ORIGIN.length());
                    if (FILES.contains(file)) try {
                        String mime = file.endsWith(".mjs") ? "text/javascript" : file.endsWith(".css") ? "text/css" : "text/html";
                        return new WebResourceResponse(mime, "UTF-8", getAssets().open(file));
                    } catch (IOException ignored) {}
                }
                return new WebResourceResponse("text/plain","UTF-8",404,"Missing",Collections.emptyMap(),null);
            }
        });
        web.addJavascriptInterface(new Bridge(), "DeckHost");
        if (Build.VERSION.SDK_INT >= 35) {
            FrameLayout frame = new FrameLayout(this);
            frame.setBackgroundColor(0xff080d0d);
            frame.setOnApplyWindowInsetsListener((view, insets) -> {
                Insets safe = insets.getInsets(WindowInsets.Type.systemBars() |
                    WindowInsets.Type.displayCutout() | WindowInsets.Type.ime());
                view.setPadding(safe.left, safe.top, safe.right, safe.bottom);
                return WindowInsets.CONSUMED;
            });
            frame.addView(web);
            setContentView(frame);
            frame.requestApplyInsets();
        } else {
            setContentView(web);
        }
        web.loadUrl(ORIGIN + "index.html");
    }

    boolean bluetoothPermissions() {
        String[] permissions = Build.VERSION.SDK_INT >= 31
            ? new String[]{"android.permission.BLUETOOTH_SCAN","android.permission.BLUETOOTH_CONNECT"}
            : new String[]{"android.permission.ACCESS_FINE_LOCATION"};
        for (String permission : permissions) if (checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(permissions, NEARBY); return false;
        }
        return true;
    }
    @Override public void onRequestPermissionsResult(int code, String[] perms, int[] result) {
        super.onRequestPermissionsResult(code, perms, result);
        if (code != NEARBY) return;
        if (result.length != perms.length || result.length == 0) { ble.fail("Bluetooth permission request cancelled."); return; }
        for (int value : result) if (value != PackageManager.PERMISSION_GRANTED) {
            ble.fail("Allow Bluetooth scanning in the app permissions, then connect again."); return;
        }
        ble.discover();
    }

    void event(String type, int id, String value) {
        runOnUiThread(() -> { if (web != null) web.evaluateJavascript("window.deckEvent?.(" +
            JSONObject.quote(type) + "," + id + "," + JSONObject.quote(value) + ")", null); });
    }

    final class Bridge {
        @JavascriptInterface public void open(int id) { runOnUiThread(() -> ble.open(id)); }
        @JavascriptInterface public void write(int session, int request, String data, boolean control) {
            runOnUiThread(() -> ble.write(session, request, data, control));
        }
        @JavascriptInterface public void close(int session) { runOnUiThread(() -> { if (ble.session == session) ble.close(); }); }
        @JavascriptInterface public void awake(boolean on) { runOnUiThread(() -> {
            if (on) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
            else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        }); }
        @JavascriptInterface public void photo(int id) {
            runOnUiThread(() -> document(id, PICK, new Intent(Intent.ACTION_OPEN_DOCUMENT).setType("image/*")));
        }
        @JavascriptInterface public void save(int id, String name, String mime, String data) {
            runOnUiThread(() -> {
                if (fileRequest != 0 || data.length() > 2000000 ||
                    !(mime.equals("image/png") || mime.equals("application/json"))) { event("error",id,"Cannot save this file."); return; }
                try {
                    saving = Base64.decode(data, Base64.DEFAULT);
                    document(id, SAVE, new Intent(Intent.ACTION_CREATE_DOCUMENT).setType(mime).putExtra(Intent.EXTRA_TITLE, name));
                } catch (IllegalArgumentException e) { event("error",id,"Invalid file data."); }
            });
        }
    }

    void document(int id, int code, Intent intent) {
        if (fileRequest != 0) { event("error",id,"Finish the current file selection."); return; }
        fileRequest = id;
        try { startActivityForResult(intent.addCategory(Intent.CATEGORY_OPENABLE),code); }
        catch (ActivityNotFoundException e) { fileRequest=0; saving=null; event("error",id,"Document picker unavailable."); }
    }

    @Override protected void onActivityResult(int code, int result, Intent data) {
        super.onActivityResult(code,result,data);
        if (code != PICK && code != SAVE) return;
        int id = fileRequest; fileRequest = 0;
        byte[] bytes = saving; saving = null;
        Uri uri = data == null ? null : data.getData();
        if (result != RESULT_OK || uri == null) { event("error",id,"File selection cancelled."); return; }
        files.execute(() -> {
            try {
                if (code == SAVE) {
                    try (OutputStream out = getContentResolver().openOutputStream(uri,"wt")) {
                        if (out == null) throw new IOException("Could not open destination.");
                        out.write(bytes);
                    }
                    event("file",id,"");
                } else {
                    BitmapFactory.Options options = new BitmapFactory.Options(); options.inJustDecodeBounds=true;
                    try (InputStream in = getContentResolver().openInputStream(uri)) { BitmapFactory.decodeStream(in,null,options); }
                    if (options.outWidth <= 0 || options.outHeight <= 0) throw new IOException("Unsupported image.");
                    int sample = 1;
                    while (Math.max(options.outWidth,options.outHeight) / sample > 1024) sample *= 2;
                    options.inSampleSize=sample; options.inJustDecodeBounds=false;
                    Bitmap image;
                    try (InputStream in = getContentResolver().openInputStream(uri)) { image=BitmapFactory.decodeStream(in,null,options); }
                    if (image == null) throw new IOException("Could not read image.");
                    Bitmap thumb=Bitmap.createBitmap(320,256,Bitmap.Config.ARGB_8888);
                    Canvas canvas=new Canvas(thumb); canvas.drawColor(Color.BLACK);
                    float scale=Math.min(320f/image.getWidth(),256f/image.getHeight());
                    float x=(320-image.getWidth()*scale)/2, y=(256-image.getHeight()*scale)/2;
                    canvas.drawBitmap(image,null,new RectF(x,y,320-x,256-y),new Paint(Paint.FILTER_BITMAP_FLAG));
                    ByteArrayOutputStream png=new ByteArrayOutputStream();
                    thumb.compress(Bitmap.CompressFormat.PNG,100,png); image.recycle(); thumb.recycle();
                    event("file",id,Base64.encodeToString(png.toByteArray(),Base64.NO_WRAP));
                }
            } catch (Exception e) { event("error",id,e.getMessage()==null ? "File operation failed." : e.getMessage()); }
        });
    }
    @Override protected void onDestroy() {
        ble.close(); files.shutdownNow(); web.removeJavascriptInterface("DeckHost"); web.destroy(); web=null;
        super.onDestroy();
    }
}
