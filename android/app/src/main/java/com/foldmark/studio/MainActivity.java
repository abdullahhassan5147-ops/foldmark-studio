package com.foldmark.studio;

import android.app.Activity;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

import org.json.JSONObject;

import java.io.BufferedReader;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;

/**
 * Foldmark Studio 9.0 — Android shell.
 *
 * The engine is the Rust core compiled to WebAssembly, running in this
 * WebView on the phone. The shell does four things only: show the page,
 * open the system file picker, receive share-sheet intents ("Share to
 * Foldmark") and the quick-goal widget, and hand external links
 * (complaints) to the browser. The app declares ZERO permissions — in
 * particular no INTERNET — so nothing can be uploaded.
 *
 * Shared text is placed in the goal box for the user to review and edit;
 * it is never sent anywhere automatically. Shared files: small text files
 * are read and shown the same way; other files get an honest note telling
 * the user to pick them with the file picker (the WebView file input is
 * the supported path for binary formats like PDF/DOCX).
 */
public class MainActivity extends Activity {
    public static final String EXTRA_QUICK_GOAL = "com.foldmark.studio.QUICK_GOAL";
    private static final int PICK_FILES = 41;
    private static final int MAX_SHARED_TEXT_CHARS = 200_000;

    private WebView webView;
    private ValueCallback<Uri[]> fileCallback;
    private boolean pageLoaded = false;
    private String pendingSharedText = null;
    private String pendingNote = null;
    private boolean pendingQuickGoal = false;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        webView = new WebView(this);
        WebSettings settings = webView.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setAllowFileAccess(true);
        settings.setAllowContentAccess(true);
        settings.setMediaPlaybackRequiresUserGesture(true);

        webView.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                String url = request.getUrl().toString();
                if (url.startsWith("file:///android_asset/")) {
                    return false;
                }
                // Complaints and any other external link open in the browser.
                startActivity(new Intent(Intent.ACTION_VIEW, Uri.parse(url)));
                return true;
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                pageLoaded = true;
                applyPendingIntent();
            }
        });

        webView.setWebChromeClient(new WebChromeClient() {
            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback,
                                             FileChooserParams params) {
                if (fileCallback != null) {
                    fileCallback.onReceiveValue(null);
                }
                fileCallback = callback;
                Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
                intent.addCategory(Intent.CATEGORY_OPENABLE);
                intent.setType("*/*");
                intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
                startActivityForResult(intent, PICK_FILES);
                return true;
            }
        });

        setContentView(webView);
        handleIntent(getIntent());
        webView.loadUrl("file:///android_asset/index.html");
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleIntent(intent);
        if (pageLoaded) {
            applyPendingIntent();
        }
    }

    /** Extract share-sheet / widget payload into pending fields. */
    private void handleIntent(Intent intent) {
        if (intent == null) {
            return;
        }
        if (intent.getBooleanExtra(EXTRA_QUICK_GOAL, false)) {
            pendingQuickGoal = true;
        }
        String action = intent.getAction();
        if (!Intent.ACTION_SEND.equals(action)
                && !Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            return;
        }
        String subject = intent.getStringExtra(Intent.EXTRA_SUBJECT);
        String text = intent.getStringExtra(Intent.EXTRA_TEXT);
        StringBuilder shared = new StringBuilder();
        if (subject != null && !subject.trim().isEmpty()) {
            shared.append(subject.trim()).append("\n\n");
        }
        if (text != null && !text.trim().isEmpty()) {
            shared.append(text.trim());
        }
        ArrayList<Uri> streams = new ArrayList<>();
        if (Intent.ACTION_SEND_MULTIPLE.equals(action)) {
            ArrayList<Uri> list = intent.getParcelableArrayListExtra(Intent.EXTRA_STREAM);
            if (list != null) {
                streams.addAll(list);
            }
        } else {
            Uri single = intent.getParcelableExtra(Intent.EXTRA_STREAM);
            if (single != null) {
                streams.add(single);
            }
        }
        int unreadable = 0;
        for (Uri uri : streams) {
            String content = readSmallText(uri);
            if (content != null && !content.trim().isEmpty()) {
                if (shared.length() > 0) {
                    shared.append("\n\n");
                }
                shared.append(content.trim());
            } else {
                unreadable++;
            }
        }
        if (shared.length() > 0) {
            pendingSharedText = shared.length() > MAX_SHARED_TEXT_CHARS
                    ? shared.substring(0, MAX_SHARED_TEXT_CHARS) : shared.toString();
            pendingNote = "Shared to Foldmark — review it in the goal box, "
                    + "pick files if needed, then prepare the package.";
        }
        if (unreadable > 0) {
            pendingNote = unreadable + " shared file(s) could not be read as text. "
                    + "Use Choose files in Foldmark to add PDFs/documents so the "
                    + "engine can extract them properly.";
            if (pendingSharedText == null) {
                pendingQuickGoal = true;
            }
        }
    }

    /** Read a shared stream only if it is small plain text; else null. */
    private String readSmallText(Uri uri) {
        try {
            String type = getContentResolver().getType(uri);
            if (type != null && !type.startsWith("text/")
                    && !type.equals("application/json")) {
                return null;
            }
            try (InputStream in = getContentResolver().openInputStream(uri)) {
                if (in == null) {
                    return null;
                }
                StringBuilder sb = new StringBuilder();
                try (BufferedReader reader = new BufferedReader(
                        new InputStreamReader(in, StandardCharsets.UTF_8))) {
                    char[] buf = new char[8192];
                    int n;
                    while ((n = reader.read(buf)) != -1) {
                        sb.append(buf, 0, n);
                        if (sb.length() > MAX_SHARED_TEXT_CHARS) {
                            break;
                        }
                    }
                }
                return sb.toString();
            }
        } catch (Exception e) {
            return null;
        }
    }

    /** Inject pending share/widget state into the page, safely quoted. */
    private void applyPendingIntent() {
        if (webView == null) {
            return;
        }
        StringBuilder js = new StringBuilder("(function(){");
        if (pendingSharedText != null) {
            js.append("var g=document.getElementById('goal');")
              .append("if(g){g.value=").append(JSONObject.quote(pendingSharedText))
              .append(";g.focus();g.scrollIntoView();}");
            pendingSharedText = null;
        } else if (pendingQuickGoal) {
            js.append("var g=document.getElementById('goal');")
              .append("if(g){g.focus();g.scrollIntoView();}");
            pendingQuickGoal = false;
        }
        if (pendingNote != null) {
            js.append("var s=document.getElementById('status-line');")
              .append("if(s){s.textContent=").append(JSONObject.quote(pendingNote))
              .append(";}");
            pendingNote = null;
        }
        js.append("})();");
        if (js.length() > "(function(){})();".length()) {
            webView.evaluateJavascript(js.toString(), null);
        }
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (requestCode != PICK_FILES || fileCallback == null) {
            return;
        }
        Uri[] results = null;
        if (resultCode == RESULT_OK && data != null) {
            if (data.getClipData() != null) {
                int count = data.getClipData().getItemCount();
                results = new Uri[count];
                for (int i = 0; i < count; i++) {
                    results[i] = data.getClipData().getItemAt(i).getUri();
                }
            } else if (data.getData() != null) {
                results = new Uri[]{data.getData()};
            }
        }
        fileCallback.onReceiveValue(results);
        fileCallback = null;
    }

    @Override
    public void onBackPressed() {
        if (webView != null && webView.canGoBack()) {
            webView.goBack();
        } else {
            super.onBackPressed();
        }
    }
}
